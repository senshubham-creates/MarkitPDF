package com.markitpdf.app;

import android.annotation.SuppressLint;
import android.graphics.Color;
import android.net.Uri;
import android.view.View;
import android.webkit.JavascriptInterface;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * The web views over the app: draw.io ("drawio") and Google ("search").
 * draw.io runs offline from files inside the APK, and nothing else loads in
 * its view.
 */
final class WebPanels {
    private static final String DRAWIO_HOST = "drawio.localhost";

    private final MainActivity activity;
    private final FrameLayout overlay;
    private final Map<String, WebView> views = new HashMap<>();

    WebPanels(MainActivity activity, FrameLayout overlay) {
        this.activity = activity;
        this.overlay = overlay;
    }

    void command(String name, String[] args) {
        if (name.equals("webOpen")) {
            open(args[0], args[1], args[2], args[3], args[4].equals("1"));
            return;
        }
        WebView view = views.get(args[0]);
        if (view == null) {
            return;
        }
        switch (name) {
            case "webPlace":
                FrameLayout.LayoutParams at = new FrameLayout.LayoutParams(
                        Integer.parseInt(args[3]), Integer.parseInt(args[4]));
                at.leftMargin = Integer.parseInt(args[1]);
                at.topMargin = Integer.parseInt(args[2]);
                view.setLayoutParams(at);
                break;
            case "webShow":
                view.setVisibility(View.VISIBLE);
                if (args[1].equals("1")) {
                    view.requestFocus();
                }
                break;
            case "webHide":
                view.setVisibility(View.INVISIBLE);
                break;
            case "webScript":
                view.evaluateJavascript(args[1], null);
                break;
            case "webLoad":
                view.loadUrl(args[1]);
                break;
            case "webClose":
                close(args[0]);
                break;
            default:
                android.util.Log.w("MarkitPDF", "unknown command " + name);
        }
    }

    /** The Back button inside the search panel: the page before. */
    boolean goBack() {
        WebView search = views.get("search");
        if (search != null && search.getVisibility() == View.VISIBLE && search.canGoBack()) {
            search.goBack();
            return true;
        }
        return false;
    }

    private void close(String name) {
        WebView view = views.remove(name);
        if (view != null) {
            overlay.removeView(view);
            view.destroy();
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private void open(String name, String url, String agent, String script, boolean dark) {
        close(name);
        WebView view = new WebView(activity);
        WebSettings settings = view.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        if (!agent.isEmpty()) {
            settings.setUserAgentString(agent);
        }
        view.setBackgroundColor(dark ? Color.rgb(30, 30, 30) : Color.WHITE);
        view.setVisibility(View.INVISIBLE);
        if (name.equals("drawio")) {
            // Only here: pages from the web never get this.
            view.addJavascriptInterface(new Ipc(), "ipc");
            view.setWebViewClient(new DrawioClient(script));
        } else {
            view.setWebViewClient(new SearchClient());
        }
        views.put(name, view);
        overlay.addView(view, new FrameLayout.LayoutParams(1, 1));
        view.loadUrl(url);
    }

    /** What draw.io says, passed on to Rust ("window.ipc" in the page). */
    private static final class Ipc {
        @JavascriptInterface
        public void postMessage(String message) {
            MainActivity.nativeEvent("pageMessage", message);
        }
    }

    private final class SearchClient extends WebViewClient {
        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            String scheme = request.getUrl().getScheme();
            if ("https".equals(scheme) || "http".equals(scheme)) {
                return false;
            }
            // Pages may not start other apps by themselves.
            if (request.hasGesture() && !"intent".equals(scheme)) {
                activity.openUrl(request.getUrl().toString());
            }
            return true;
        }

        @Override
        public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {
            MainActivity.nativeEvent("pageUrl", url);
        }
    }

    private final class DrawioClient extends WebViewClient {
        private final String script;

        DrawioClient(String script) {
            this.script = script;
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            return !DRAWIO_HOST.equals(request.getUrl().getHost());
        }

        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            Uri url = request.getUrl();
            String scheme = url.getScheme();
            if ("data".equals(scheme) || "blob".equals(scheme)) {
                return null;
            }
            String path = url.getPath();
            if (DRAWIO_HOST.equals(url.getHost()) && path != null && !path.contains("..")) {
                String file = path.equals("/") ? "index.html" : path.substring(1);
                try {
                    InputStream in = activity.getAssets().open("drawio/" + file);
                    if (file.equals("index.html")) {
                        in = withScript(in);
                    }
                    return answer(200, "OK", mime(file), in);
                } catch (IOException e) {
                    // Not one of draw.io's files.
                }
            }
            return answer(404, "Not Found", "text/plain", new ByteArrayInputStream(new byte[0]));
        }

        /** The page with the bridge to the app before its own scripts. */
        private InputStream withScript(InputStream page) throws IOException {
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            try (InputStream in = page) {
                byte[] buffer = new byte[8192];
                int n;
                while ((n = in.read(buffer)) > 0) {
                    bytes.write(buffer, 0, n);
                }
            }
            String html = new String(bytes.toByteArray(), StandardCharsets.UTF_8);
            int head = html.toLowerCase(Locale.ROOT).indexOf("<head>") + "<head>".length();
            html = html.substring(0, head) + "<script>" + script + "</script>"
                    + html.substring(head);
            return new ByteArrayInputStream(html.getBytes(StandardCharsets.UTF_8));
        }
    }

    private static WebResourceResponse answer(int code, String reason, String type, InputStream in) {
        String encoding = type.startsWith("text/") || type.contains("json") ? "utf-8" : null;
        return new WebResourceResponse(type, encoding, code, reason, new HashMap<>(), in);
    }

    private static String mime(String file) {
        String ext = file.substring(file.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
        switch (ext) {
            case "html":
            case "htm":
                return "text/html";
            case "js":
            case "mjs":
                return "text/javascript";
            case "css":
                return "text/css";
            case "txt":
                return "text/plain";
            case "json":
                return "application/json";
            case "xml":
                return "application/xml";
            case "svg":
                return "image/svg+xml";
            case "png":
                return "image/png";
            case "gif":
                return "image/gif";
            case "jpg":
            case "jpeg":
                return "image/jpeg";
            case "ico":
                return "image/x-icon";
            case "woff":
                return "font/woff";
            case "woff2":
                return "font/woff2";
            case "ttf":
                return "font/ttf";
            case "wasm":
                return "application/wasm";
            default:
                return "application/octet-stream";
        }
    }
}
