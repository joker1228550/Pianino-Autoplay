(() => {
    const token = __TOKEN__;
    const url = __URL__;
    const key = "__pianino_browser_capture_" + token;
    const bridge = window.chrome && window.chrome.webview;
    if (!bridge || new URL(url).origin !== location.origin) return false;
    const controller = new AbortController();
    const pending = new Map();
    const post = value => bridge.postMessage({tag:"PIANINO-BROWSER-1", token, ...value});
    const receive = event => {
        const value = event.data;
        if (value && value.tag === "PIANINO-BROWSER-ACK-1" && value.token === token && pending.has(value.index)) {
            pending.get(value.index)();
            pending.delete(value.index);
        }
    };
    bridge.addEventListener("message", receive);
    Object.defineProperty(window, key, {value:controller, configurable:true});
    const timeout = setTimeout(() => controller.abort(), 55000);
    (async () => {
        let reader;
        try {
            const response = await fetch(url, {
                method:"GET", credentials:"same-origin", mode:"same-origin", redirect:"error",
                cache:"no-store", headers:{"X-Pianino-Capture":token}, signal:controller.signal
            });
            if (!response.ok) { post({kind:"failed",error:"http"}); return; }
            if (response.url !== url || !response.body) { post({kind:"failed",error:"source"}); return; }
            const declared = Number(response.headers.get("Content-Length"));
            if (declared > 33554432) { post({kind:"failed",error:"oversize"}); return; }
            post({kind:"begin", url:response.url, status:response.status});
            reader = response.body.getReader();
            let bytes = 0, index = 0;
            for (;;) {
                const next = await reader.read();
                if (next.done) break;
                if (next.value.byteLength > 33554432 - bytes) { post({kind:"failed",error:"oversize"}); return; }
                bytes += next.value.byteLength;
                for (let offset = 0; offset < next.value.byteLength; offset += 32768) {
                    const piece = next.value.subarray(offset, offset + 32768);
                    let binary = "";
                    for (let i=0; i<piece.byteLength; i++) binary += String.fromCharCode(piece[i]);
                    await new Promise((resolve, reject) => {
                        const abort = () => { pending.delete(index); reject(new DOMException("cancelled", "AbortError")); };
                        if (controller.signal.aborted) { abort(); return; }
                        controller.signal.addEventListener("abort", abort, {once:true});
                        pending.set(index, () => { controller.signal.removeEventListener("abort", abort); resolve(); });
                        post({kind:"chunk", index, data:btoa(binary)});
                    });
                    index++;
                }
            }
            post({kind:"done", bytes, chunks:index});
        } catch (error) {
            post({kind:"failed",error:controller.signal.aborted ? "cancelled" : "failed"});
        } finally {
            controller.abort();
            if (reader) { try { await reader.cancel(); } catch (_) {} }
            clearTimeout(timeout);
            bridge.removeEventListener("message", receive);
            pending.clear();
            delete window[key];
        }
    })();
    return true;
})()
