// MarkitPDF bridge for draw.io's embed mode (proto=json), run before the page.
//
// draw.io sends its events to `EditorUi.prototype.embedMessageSource` (an
// official hook for embedders). This makes that a message port whose
// postMessage goes to the app (window.ipc), and lets the app deliver its own
// messages as if they came from that port.
(function () {
  if (window.__markit) return;
  var host = new MessageChannel().port1;
  host.postMessage = function (msg) {
    window.ipc.postMessage(typeof msg === 'string' ? msg : JSON.stringify(msg));
  };
  var hook = function () {
    if (window.EditorUi && EditorUi.prototype && EditorUi.prototype.embedMessageSource !== host) {
      EditorUi.prototype.embedMessageSource = host;
    }
  };
  // app.min.js has run when its script element loads, before App.main.
  document.addEventListener('load', hook, true);
  window.addEventListener('load', hook, true);
  // A few of draw.io's actions (Save, Save & Exit) post to window.parent,
  // which is this window itself here: pass those on too.
  window.addEventListener('message', function (evt) {
    if (evt.source !== window || typeof evt.data !== 'string') return;
    try {
      var msg = JSON.parse(evt.data);
      if (msg && typeof msg.event === 'string') window.ipc.postMessage(evt.data);
    } catch (e) {
      // Not one of draw.io's events.
    }
  });
  window.__markit = {
    send: function (msg) {
      hook();
      window.dispatchEvent(new MessageEvent('message', {
        data: msg, origin: window.location.origin, source: host
      }));
    }
  };
})();
