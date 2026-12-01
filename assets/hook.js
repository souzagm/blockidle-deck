(() => {
  if (window.__BLOCKIDLE_ANALYST_HOOKED__) return;
  window.__BLOCKIDLE_ANALYST_HOOKED__ = true;

  const SOURCE_TAG = 'blockidle-analyst-hook';

  function emit(packet) {
    try {
      window.postMessage(
        {
          source: SOURCE_TAG,
          packet: {
            ...packet,
            capturedAt: Date.now(),
            pageUrl: window.location.href
          }
        },
        '*'
      );
    } catch {
      // Nunca interrompe o jogo
    }
  }

  function tryParseJson(text) {
    if (typeof text !== 'string') return null;
    const trimmed = text.trim();
    if (!trimmed) return null;

    // JSON padrão
    if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
      try {
        return { format: 'json', eventName: null, data: JSON.parse(trimmed) };
      } catch {
        return null;
      }
    }

    // Formato Socket.IO / Engine.IO: ex. 42["eventName", {...}] ou 42/ns,["event", {...}]
    const sioMatch = trimmed.match(/^\d+(?:\/[^,]+,)?(\[[\s\S]*\])$/);
    if (sioMatch) {
      try {
        const parsed = JSON.parse(sioMatch[1]);
        if (Array.isArray(parsed)) {
          return {
            format: 'socketio',
            eventName: typeof parsed[0] === 'string' ? parsed[0] : null,
            data: parsed.length > 1 ? parsed.slice(1) : parsed
          };
        }
      } catch {
        return null;
      }
    }

    return null;
  }

  function decodeBinaryPreview(buffer) {
    const bytes = new Uint8Array(buffer);
    // Tenta decodificar como UTF-8 caso seja JSON enviado em binário
    try {
      const text = new TextDecoder('utf-8', { fatal: false }).decode(bytes);
      const parsed = tryParseJson(text);
      if (parsed) return parsed;
    } catch {
      // segue como binário
    }

    const previewHex = Array.from(bytes.slice(0, 32))
      .map((b) => b.toString(16).padStart(2, '0'))
      .join(' ');
    const previewAscii = Array.from(bytes.slice(0, 120))
      .map((b) => (b >= 32 && b <= 126 ? String.fromCharCode(b) : '.'))
      .join('');

    return {
      format: 'binary',
      eventName: `binary_${bytes.length}b`,
      data: {
        byteLength: bytes.length,
        firstBytesHex: previewHex,
        asciiPreview: previewAscii
      }
    };
  }

  // Sinaliza que o hook foi injetado corretamente nesta aba/frame
  setTimeout(() => {
    emit({
      transport: 'system',
      method: 'INIT',
      url: window.location.href,
      status: 200,
      format: 'json',
      eventName: 'hook_ready',
      data: {
        href: window.location.href,
        isTopFrame: window.top === window,
        localStorageKeys: Object.keys(window.localStorage || {}).slice(0, 30)
      }
    });
  }, 500);

  // 1. Hook somente leitura em fetch()
  const originalFetch = window.fetch;
  if (typeof originalFetch === 'function') {
    window.fetch = function (...args) {
      const requestInfo = args[0];
      const requestInit = args[1] || {};
      const url =
        typeof requestInfo === 'string'
          ? requestInfo
          : requestInfo instanceof URL
            ? requestInfo.href
            : requestInfo?.url || '';
      const method = (requestInit.method || requestInfo?.method || 'GET').toUpperCase();

      const promise = originalFetch.apply(this, args);

      promise
        .then((response) => {
          try {
            if (!response || typeof response.clone !== 'function') return;
            // Ignora assets estáticos e mapas 3D pesados
            if (
              /\.(png|jpg|jpeg|webp|gif|svg|woff2?|ttf|css|mp3|ogg|wav)(\?|$)/i.test(url) ||
              /(^|\/)(mapas|tex)\/[^/]+\.json(\?|$)/i.test(url)
            ) {
              return;
            }
            const contentType = response.headers?.get('content-type') || '';
            const cloned = response.clone();
            cloned
              .text()
              .then((bodyText) => {
                const parsed = tryParseJson(bodyText);
                if (parsed) {
                  emit({
                    transport: 'fetch',
                    method,
                    url,
                    status: response.status,
                    format: parsed.format,
                    eventName: parsed.eventName,
                    data: parsed.data
                  });
                } else if (contentType.includes('json') || contentType.includes('event-stream')) {
                  emit({
                    transport: 'fetch',
                    method,
                    url,
                    status: response.status,
                    format: contentType,
                    eventName: 'non_json_api',
                    data: { contentType, preview: bodyText.slice(0, 500) }
                  });
                }
              })
              .catch(() => {});
          } catch {
            // Ignora silenciosamente
          }
        })
        .catch(() => {});

      return promise;
    };
  }

  // 2. Hook somente leitura em XMLHttpRequest
  const OrigXHR = window.XMLHttpRequest;
  if (OrigXHR && OrigXHR.prototype) {
    const origOpen = OrigXHR.prototype.open;
    const origSend = OrigXHR.prototype.send;

    OrigXHR.prototype.open = function (method, url, ...rest) {
      this.__ba_method = typeof method === 'string' ? method.toUpperCase() : 'GET';
      this.__ba_url = typeof url === 'string' ? url : String(url || '');
      return origOpen.call(this, method, url, ...rest);
    };

    OrigXHR.prototype.send = function (...args) {
      this.addEventListener('load', () => {
        try {
          let parsed = null;
          if (this.responseType === 'json' && this.response != null) {
            parsed = { format: 'json', eventName: null, data: this.response };
          } else if (
            (this.responseType === '' || this.responseType === 'text') &&
            typeof this.responseText === 'string'
          ) {
            parsed = tryParseJson(this.responseText);
          } else if (this.responseType === 'arraybuffer' && this.response instanceof ArrayBuffer) {
            parsed = decodeBinaryPreview(this.response);
          }

          if (parsed) {
            emit({
              transport: 'xhr',
              method: this.__ba_method || 'GET',
              url: this.__ba_url || this.responseURL || '',
              status: this.status,
              format: parsed.format,
              eventName: parsed.eventName,
              data: parsed.data
            });
          }
        } catch {
          // Ignora silenciosamente
        }
      });

      return origSend.apply(this, args);
    };
  }

  // 3. Hook somente leitura em WebSocket (texto + binário)
  const OrigWebSocket = window.WebSocket;
  if (typeof OrigWebSocket === 'function') {
    function WrappedWebSocket(url, protocols) {
      const ws =
        protocols !== undefined
          ? new OrigWebSocket(url, protocols)
          : new OrigWebSocket(url);

      const wsUrl = typeof url === 'string' ? url : String(url || '');

      emit({
        transport: 'websocket',
        method: 'CONNECT',
        url: wsUrl,
        status: 101,
        format: 'json',
        eventName: 'ws_connect',
        data: { wsUrl }
      });

      ws.addEventListener('message', (event) => {
        try {
          if (typeof event.data === 'string') {
            const parsed = tryParseJson(event.data) || {
              format: 'text',
              eventName: 'ws_text',
              data: { text: event.data.slice(0, 1000) }
            };
            emit({
              transport: 'websocket',
              method: 'RECV',
              url: wsUrl,
              status: 101,
              format: parsed.format,
              eventName: parsed.eventName,
              data: parsed.data
            });
          } else if (event.data instanceof ArrayBuffer) {
            const parsed = decodeBinaryPreview(event.data);
            emit({
              transport: 'websocket',
              method: 'RECV_BIN',
              url: wsUrl,
              status: 101,
              format: parsed.format,
              eventName: parsed.eventName,
              data: parsed.data
            });
          } else if (event.data instanceof Blob) {
            event.data
              .arrayBuffer()
              .then((buf) => {
                const parsed = decodeBinaryPreview(buf);
                emit({
                  transport: 'websocket',
                  method: 'RECV_BLOB',
                  url: wsUrl,
                  status: 101,
                  format: parsed.format,
                  eventName: parsed.eventName,
                  data: parsed.data
                });
              })
              .catch(() => {});
          }
        } catch {
          // Ignora silenciosamente
        }
      });

      return ws;
    }

    WrappedWebSocket.prototype = OrigWebSocket.prototype;
    WrappedWebSocket.CONNECTING = OrigWebSocket.CONNECTING;
    WrappedWebSocket.OPEN = OrigWebSocket.OPEN;
    WrappedWebSocket.CLOSING = OrigWebSocket.CLOSING;
    WrappedWebSocket.CLOSED = OrigWebSocket.CLOSED;
    window.WebSocket = WrappedWebSocket;
  }

  // 4. Hook somente leitura em EventSource (Server-Sent Events)
  const OrigEventSource = window.EventSource;
  if (typeof OrigEventSource === 'function') {
    function WrappedEventSource(url, config) {
      const es = config !== undefined ? new OrigEventSource(url, config) : new OrigEventSource(url);
      const esUrl = typeof url === 'string' ? url : String(url || '');

      es.addEventListener('message', (event) => {
        try {
          const parsed = tryParseJson(event.data) || {
            format: 'sse',
            eventName: 'sse_message',
            data: { text: String(event.data || '').slice(0, 1000) }
          };
          emit({
            transport: 'sse',
            method: 'RECV',
            url: esUrl,
            status: 200,
            format: parsed.format,
            eventName: parsed.eventName,
            data: parsed.data
          });
        } catch {
          // Ignora silenciosamente
        }
      });

      return es;
    }

    WrappedEventSource.prototype = OrigEventSource.prototype;
    WrappedEventSource.CONNECTING = OrigEventSource.CONNECTING;
    WrappedEventSource.OPEN = OrigEventSource.OPEN;
    WrappedEventSource.CLOSED = OrigEventSource.CLOSED;
    window.EventSource = WrappedEventSource;
  }
})();
