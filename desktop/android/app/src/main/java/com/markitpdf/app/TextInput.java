package com.markitpdf.app;

import android.content.Context;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

/**
 * Where the on-screen keyboard types. The app draws its own text fields, so
 * this view is invisible: it only passes on what is typed.
 */
final class TextInput extends View {
    private boolean secret;
    /** The word being composed, not final yet. */
    private String composing = "";

    TextInput(Context context) {
        super(context);
        setFocusable(true);
        setFocusableInTouchMode(true);
        setDefaultFocusHighlightEnabled(false);
    }

    void show(boolean wanted, boolean secretText) {
        InputMethodManager keyboard = getContext().getSystemService(InputMethodManager.class);
        if (wanted) {
            boolean changed = secret != secretText;
            secret = secretText;
            requestFocus();
            if (changed) {
                keyboard.restartInput(this);
            }
            keyboard.showSoftInput(this, 0);
        } else {
            composing = "";
            // A web view may have taken over the keyboard; leave it then.
            if (hasFocus()) {
                keyboard.hideSoftInputFromWindow(getWindowToken(), 0);
                keyboard.restartInput(this);
            }
        }
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return true;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        info.inputType = InputType.TYPE_CLASS_TEXT
                | (secret
                        ? InputType.TYPE_TEXT_VARIATION_PASSWORD
                        : InputType.TYPE_TEXT_FLAG_MULTI_LINE);
        info.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI
                | EditorInfo.IME_FLAG_NO_ENTER_ACTION;
        composing = "";
        return new Connection();
    }

    private final class Connection extends BaseInputConnection {
        Connection() {
            super(TextInput.this, false);
        }

        @Override
        public boolean setComposingText(CharSequence text, int cursor) {
            composing = text.toString();
            MainActivity.nativeEvent("preedit", composing);
            return true;
        }

        @Override
        public boolean commitText(CharSequence text, int cursor) {
            composing = "";
            MainActivity.nativeEvent("commit", text.toString());
            return true;
        }

        @Override
        public boolean finishComposingText() {
            if (!composing.isEmpty()) {
                String word = composing;
                composing = "";
                MainActivity.nativeEvent("commit", word);
            }
            return true;
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            MainActivity.nativeEvent("delete", before + "," + after);
            return true;
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            return deleteSurroundingText(before, after);
        }

        @Override
        public boolean performEditorAction(int action) {
            MainActivity.nativeEvent("commit", "\n");
            return true;
        }

        /** Copy, cut and paste from the keyboard's own editing tools. */
        @Override
        public boolean performContextMenuAction(int id) {
            if (id == android.R.id.copy) {
                MainActivity.nativeEvent("edit", "copy");
            } else if (id == android.R.id.cut) {
                MainActivity.nativeEvent("edit", "cut");
            } else if (id == android.R.id.selectAll) {
                MainActivity.nativeEvent("edit", "all");
            } else if (id == android.R.id.paste || id == android.R.id.pasteAsPlainText) {
                String text = ((MainActivity) getContext()).query("clipboardText");
                MainActivity.nativeEvent("paste", text);
            } else {
                return false;
            }
            return true;
        }

        @Override
        public boolean sendKeyEvent(KeyEvent event) {
            if (event.getAction() != KeyEvent.ACTION_DOWN) {
                return true;
            }
            String key = keyName(event.getKeyCode());
            if (key != null) {
                MainActivity.nativeEvent("key", key);
            } else if (event.getUnicodeChar() != 0) {
                String text = new String(Character.toChars(event.getUnicodeChar()));
                MainActivity.nativeEvent("commit", text);
            }
            return true;
        }
    }

    /** egui's name for a key that types nothing. */
    private static String keyName(int code) {
        switch (code) {
            case KeyEvent.KEYCODE_DEL:
                return "Backspace";
            case KeyEvent.KEYCODE_FORWARD_DEL:
                return "Delete";
            case KeyEvent.KEYCODE_ENTER:
            case KeyEvent.KEYCODE_NUMPAD_ENTER:
                return "Enter";
            case KeyEvent.KEYCODE_DPAD_LEFT:
                return "Left";
            case KeyEvent.KEYCODE_DPAD_RIGHT:
                return "Right";
            case KeyEvent.KEYCODE_DPAD_UP:
                return "Up";
            case KeyEvent.KEYCODE_DPAD_DOWN:
                return "Down";
            case KeyEvent.KEYCODE_MOVE_HOME:
                return "Home";
            case KeyEvent.KEYCODE_MOVE_END:
                return "End";
            case KeyEvent.KEYCODE_TAB:
                return "Tab";
            default:
                return null;
        }
    }
}
