package com.markitpdf.app;

import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.res.Configuration;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.view.HapticFeedbackConstants;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;

import androidx.core.content.FileProvider;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;

import com.google.androidgamesdk.GameActivity;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/**
 * The Android side of MarkitPDF. The app (screens, tools, notes) is the Rust
 * library "markitpdf", which draws itself; see desktop/src/android.rs. This
 * class does what only Android can, when Rust asks through {@link #command},
 * and reports back through {@link #nativeEvent}.
 */
public class MainActivity extends GameActivity {
    static {
        System.loadLibrary("markitpdf");
    }

    static native void nativeEvent(String name, String text);

    static native void nativeInsets(int left, int top, int right, int bottom);

    private static final int PICK_PDF = 1;
    private static final int PICK_BACKGROUND = 2;
    private static final int PICK_NOTE_PICTURE = 4;
    private static final int SAVE = 3;

    /** File copying, one job at a time, off the main thread. */
    private final ExecutorService files = Executors.newSingleThreadExecutor();

    private FrameLayout overlay;
    private TextInput textInput;
    private WebPanels panels;
    /** The finished file waiting for Android to say where it goes. */
    private File outgoing;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        super.onCreate(savedInstanceState);

        // Over the app's own drawing: the hidden text field and web views.
        overlay = new FrameLayout(this);
        addContentView(overlay, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        textInput = new TextInput(this);
        overlay.addView(textInput, new FrameLayout.LayoutParams(1, 1));
        panels = new WebPanels(this, overlay);

        ViewCompat.setOnApplyWindowInsetsListener(overlay, (view, insets) -> {
            Insets i = insets.getInsets(WindowInsetsCompat.Type.systemBars()
                    | WindowInsetsCompat.Type.displayCutout()
                    | WindowInsetsCompat.Type.ime());
            nativeInsets(i.left, i.top, i.right, i.bottom);
            return insets;
        });
        reportDarkMode(getResources().getConfiguration());

        if (savedInstanceState == null) {
            openFrom(getIntent());
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        openFrom(intent);
    }

    @Override
    public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        reportDarkMode(config);
    }

    private void reportDarkMode(Configuration config) {
        int night = config.uiMode & Configuration.UI_MODE_NIGHT_MASK;
        nativeEvent("dark", night == Configuration.UI_MODE_NIGHT_YES ? "1" : "0");
    }

    @Override
    protected void onPause() {
        // Returns once the last changes are on disk.
        nativeEvent("pause", "");
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        // Rust's event loop can't start again in the same process.
        android.os.Process.killProcess(android.os.Process.myPid());
        super.onDestroy();
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (event.getKeyCode() == KeyEvent.KEYCODE_BACK) {
            if (event.getAction() == KeyEvent.ACTION_UP && !event.isCanceled()
                    && !panels.goBack()) {
                nativeEvent("back", "");
            }
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    // ----- called from Rust ------------------------------------------------

    /** Does what Rust asks. Called on Rust's thread. */
    public void command(String name, String[] args) {
        runOnUiThread(() -> {
            switch (name) {
                case "pick":
                    pick(args[0].equals("open") ? PICK_PDF
                            : args[0].equals("notePicture") ? PICK_NOTE_PICTURE
                            : PICK_BACKGROUND, args[1]);
                    break;
                case "save":
                    save(new File(args[0]), args[1], args[2]);
                    break;
                case "openUrl":
                    openUrl(args[0]);
                    break;
                case "copyText":
                    clipboard().setPrimaryClip(ClipData.newPlainText("MarkitPDF", args[0]));
                    break;
                case "copyImage":
                    copyImage(new File(args[0]));
                    break;
                case "keyboard":
                    textInput.show(args[0].equals("1"), args[1].equals("1"));
                    break;
                case "tick":
                    overlay.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
                    break;
                case "bars":
                    WindowInsetsControllerCompat bars =
                            WindowCompat.getInsetsController(getWindow(), overlay);
                    bars.setAppearanceLightStatusBars(!args[0].equals("1"));
                    bars.setAppearanceLightNavigationBars(!args[0].equals("1"));
                    break;
                case "leave":
                    moveTaskToBack(true);
                    break;
                default:
                    panels.command(name, args);
            }
        });
    }

    /** Answers Rust straight away. Called on Rust's thread. */
    public String query(String name) {
        try {
            ClipData clip = clipboard().getPrimaryClip();
            if (clip == null || clip.getItemCount() == 0) {
                return "";
            }
            ClipData.Item item = clip.getItemAt(0);
            boolean image = item.getUri() != null
                    && clip.getDescription().hasMimeType("image/*");
            if (name.equals("clipboardText")) {
                CharSequence text = image ? null : item.coerceToText(this);
                return text == null ? "" : text.toString();
            }
            if (name.equals("clipboardImage") && image) {
                return readImage(item.getUri());
            }
        } catch (IOException | RuntimeException e) {
            // Another app's clip that can't be read counts as nothing.
            android.util.Log.w("MarkitPDF", "clipboard: " + e);
        }
        return "";
    }

    private ClipboardManager clipboard() {
        return getSystemService(ClipboardManager.class);
    }

    /** The copied picture, saved as a PNG for Rust to read. */
    private String readImage(Uri uri) throws IOException {
        Bitmap bitmap;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            bitmap = BitmapFactory.decodeStream(in);
        }
        if (bitmap == null) {
            return "";
        }
        File png = new File(getCacheDir(), "pasted.png");
        try (OutputStream out = new FileOutputStream(png)) {
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out);
        }
        return png.getPath();
    }

    private void copyImage(File png) {
        files.execute(() -> {
            try {
                // Its own folder: the next save clears "outgoing".
                File dir = new File(getFilesDir(), "copied");
                dir.mkdirs();
                File kept = new File(dir, "screenshot.png");
                copy(new FileInputStream(png), new FileOutputStream(kept));
                Uri uri = FileProvider.getUriForFile(this, getPackageName() + ".files", kept);
                clipboard().setPrimaryClip(
                        ClipData.newUri(getContentResolver(), "MarkitPDF screenshot", uri));
            } catch (IOException e) {
                android.util.Log.w("MarkitPDF", "copy picture: " + e);
            }
        });
    }

    /** Opens a web page. Nothing else: addresses come from PDFs and notes. */
    void openUrl(String url) {
        String scheme = Uri.parse(url).getScheme();
        if (!"https".equalsIgnoreCase(scheme) && !"http".equalsIgnoreCase(scheme)) {
            return;
        }
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url))
                    .addCategory(Intent.CATEGORY_BROWSABLE));
        } catch (ActivityNotFoundException e) {
            nativeEvent("failed", "No app on this phone opens web links");
        }
    }

    // ----- files -----------------------------------------------------------

    private void pick(int request, String type) {
        start(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType(type), request);
    }

    /**
     * Asks where to save a file Rust has made. Markdown notes with pictures
     * become one zip file, because Android hands out one file at a time.
     */
    private void save(File file, String name, String type) {
        File images = new File(file.getParentFile(), "images");
        if (type.equals("text/markdown") && images.isDirectory()) {
            name = name.replaceAll("\\.md$", "") + ".zip";
            type = "application/zip";
        }
        outgoing = file;
        start(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType(type)
                .putExtra(Intent.EXTRA_TITLE, name), SAVE);
    }

    @SuppressWarnings("deprecation")
    private void start(Intent intent, int request) {
        try {
            startActivityForResult(intent, request);
        } catch (ActivityNotFoundException e) {
            nativeEvent("failed", "This phone has no file picker");
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (result != RESULT_OK || data == null || data.getData() == null) {
            return;
        }
        Uri uri = data.getData();
        switch (request) {
            case PICK_PDF:
                bringIn(uri, "open", "document.pdf");
                break;
            case PICK_BACKGROUND:
                bringIn(uri, "background", "background.jpg");
                break;
            case PICK_NOTE_PICTURE:
                bringIn(uri, "notePicture", "note-picture.jpg");
                break;
            case SAVE:
                sendOut(uri);
                break;
            default:
        }
    }

    /** A PDF opened with the app or shared to it. */
    @SuppressWarnings("deprecation")
    private void openFrom(Intent intent) {
        if (intent == null) {
            return;
        }
        Uri uri = null;
        if (Intent.ACTION_VIEW.equals(intent.getAction())) {
            uri = intent.getData();
        } else if (Intent.ACTION_SEND.equals(intent.getAction())) {
            uri = intent.getParcelableExtra(Intent.EXTRA_STREAM);
        }
        // Only files another app lends us, never a path into our own folder.
        if (uri != null && "content".equals(uri.getScheme())
                && !(getPackageName() + ".files").equals(uri.getAuthority())) {
            bringIn(uri, "open", "document.pdf");
        }
    }

    /** Copies a file into the app and tells Rust where it is. */
    private void bringIn(Uri uri, String event, String fallbackName) {
        files.execute(() -> {
            try {
                File dir = new File(getCacheDir(), "incoming");
                dir.mkdirs();
                File to = new File(dir, displayName(uri, fallbackName));
                InputStream in = getContentResolver().openInputStream(uri);
                if (in == null) {
                    throw new IOException("the file can't be read");
                }
                copy(in, new FileOutputStream(to));
                nativeEvent(event, to.getPath());
            } catch (IOException | RuntimeException e) {
                nativeEvent("failed", "Could not open that file: " + e.getMessage());
            }
        });
    }

    /** The file's name, made safe to use inside our own folder. */
    private String displayName(Uri uri, String fallback) {
        String name = null;
        try (Cursor c = getContentResolver().query(
                uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst()) {
                name = c.getString(0);
            }
        } catch (RuntimeException e) {
            android.util.Log.w("MarkitPDF", "file name: " + e);
        }
        if (name == null) {
            return fallback;
        }
        name = name.replaceAll("[/\\\\\\x00-\\x1f]", "_").trim();
        if (name.length() > 100) {
            name = name.substring(name.length() - 100);
        }
        return name.isEmpty() || name.matches("\\.+") ? fallback : name;
    }

    private void sendOut(Uri uri) {
        File file = outgoing;
        if (file == null) {
            return;
        }
        files.execute(() -> {
            try {
                OutputStream out = getContentResolver().openOutputStream(uri, "wt");
                if (out == null) {
                    throw new IOException("the place can't be written to");
                }
                File images = new File(file.getParentFile(), "images");
                if (images.isDirectory()) {
                    zip(file, images, out);
                } else {
                    copy(new FileInputStream(file), out);
                }
                nativeEvent("saved", displayName(uri, file.getName()));
            } catch (IOException | RuntimeException e) {
                nativeEvent("failed", "Not saved: " + e.getMessage());
            }
        });
    }

    private static void zip(File notes, File images, OutputStream to) throws IOException {
        try (ZipOutputStream out = new ZipOutputStream(to)) {
            out.putNextEntry(new ZipEntry(notes.getName()));
            pour(new FileInputStream(notes), out);
            File[] pictures = images.listFiles();
            for (File f : pictures == null ? new File[0] : pictures) {
                out.putNextEntry(new ZipEntry("images/" + f.getName()));
                pour(new FileInputStream(f), out);
            }
        }
    }

    private static void copy(InputStream in, OutputStream to) throws IOException {
        try (OutputStream out = to) {
            pour(in, out);
        }
    }

    private static void pour(InputStream from, OutputStream out) throws IOException {
        try (InputStream in = from) {
            byte[] buffer = new byte[64 * 1024];
            int n;
            while ((n = in.read(buffer)) > 0) {
                out.write(buffer, 0, n);
            }
        }
    }
}
