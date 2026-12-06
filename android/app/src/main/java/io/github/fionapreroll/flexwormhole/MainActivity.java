// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.flexwormhole;

import android.Manifest;
import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.media.MediaScannerConnection;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.storage.StorageManager;
import android.os.storage.StorageVolume;
import android.provider.OpenableColumns;
import android.provider.Settings;
import android.util.Log;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The app's only activity. The UI and all logic live in the Rust library
 * (libflexwormhole.so), which NativeActivity loads. This class adds what Rust
 * cannot reach through the NDK: storage access settings, storage volumes,
 * shared files and text, the camera and the foreground service. Rust calls
 * the public methods through JNI, from its own thread; they return plain
 * strings, often JSON, so the JNI side stays simple.
 */
public class MainActivity extends NativeActivity {
    private static final String TAG = "Flexwormhole";
    private static final int REQUEST_STORAGE = 1;
    private static final int REQUEST_CAMERA = 2;
    private static final int REQUEST_NOTIFICATIONS = 3;

    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final Object lock = new Object();
    /** What another app shared with us, as JSON for Rust; guarded by lock. */
    private String shared;
    private boolean sharing;
    private QrCamera camera;
    private volatile boolean cameraPermissionPending;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Intent intent = getIntent();
        boolean fromHistory = intent != null
                && (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
        if (savedInstanceState == null && !fromHistory) {
            handleIntent(intent);
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (Updater.onStatus(this, intent)) {
            return;
        }
        setIntent(intent);
        handleIntent(intent);
    }

    @Override
    protected void onPause() {
        // Free the camera for other apps; Rust restarts it when needed.
        QrCamera c = camera;
        if (c != null) {
            c.stop();
        }
        super.onPause();
    }

    // ---- Storage ----

    /** Whether the app may read all files on shared storage and USB drives. */
    public boolean hasAllFilesAccess() {
        if (Build.VERSION.SDK_INT >= 30) {
            return Environment.isExternalStorageManager();
        }
        return checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE)
                == PackageManager.PERMISSION_GRANTED
                && checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE)
                == PackageManager.PERMISSION_GRANTED;
    }

    /** requestAllFilesAccess() results. */
    private static final int OPENED_NOTHING = 0;
    private static final int OPENED_ACCESS_SCREEN = 1;
    private static final int OPENED_APP_INFO = 2;

    /**
     * Opens the settings screen for "All files access", or asks for the
     * storage permissions before Android 11. Some TV boxes lack that screen;
     * then it opens the app's info page, where Permissions has the switch.
     * Returns OPENED_ACCESS_SCREEN, OPENED_APP_INFO or OPENED_NOTHING.
     */
    public int requestAllFilesAccess() {
        if (Build.VERSION.SDK_INT < 30) {
            runOnUiThread(() -> requestPermissions(new String[] {
                    Manifest.permission.READ_EXTERNAL_STORAGE,
                    Manifest.permission.WRITE_EXTERNAL_STORAGE }, REQUEST_STORAGE));
            return OPENED_ACCESS_SCREEN;
        }
        Intent[] tries = {
                new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                        Uri.parse("package:" + getPackageName())),
                new Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION),
        };
        for (Intent intent : tries) {
            if (launch(intent)) {
                return OPENED_ACCESS_SCREEN;
            }
        }
        return openAppSettings() ? OPENED_APP_INFO : OPENED_NOTHING;
    }

    /** Opens the app's info page in the system settings. */
    public boolean openAppSettings() {
        Intent intent = new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.parse("package:" + getPackageName()));
        if (launch(intent)) {
            return true;
        }
        // Last resort: try even if the lookup found nothing.
        try {
            startActivity(intent);
            return true;
        } catch (ActivityNotFoundException | SecurityException e) {
            Log.i(TAG, "Cannot open the app info", e);
            return false;
        }
    }

    /**
     * Starts a settings screen if some app handles the intent. Checking
     * first matters: on some TV boxes the intent resolves to nothing, or
     * starting it throws.
     */
    private boolean launch(Intent intent) {
        try {
            if (intent.resolveActivity(getPackageManager()) == null) {
                Log.i(TAG, "No settings screen for " + intent.getAction());
                return false;
            }
            startActivity(intent);
            return true;
        } catch (ActivityNotFoundException | SecurityException e) {
            Log.i(TAG, "Cannot open " + intent.getAction(), e);
            return false;
        }
    }

    /**
     * Mounted storage volumes (internal storage, SD cards, USB drives) as a
     * JSON array of {path, label, removable}.
     */
    public String storageVolumes() {
        JSONArray result = new JSONArray();
        try {
            StorageManager sm = getSystemService(StorageManager.class);
            for (StorageVolume v : sm.getStorageVolumes()) {
                String state = v.getState();
                if (!Environment.MEDIA_MOUNTED.equals(state)
                        && !Environment.MEDIA_MOUNTED_READ_ONLY.equals(state)) {
                    continue;
                }
                File dir = volumeDirectory(v);
                if (dir == null) {
                    continue;
                }
                JSONObject o = new JSONObject();
                o.put("path", dir.getAbsolutePath());
                o.put("label", v.getDescription(this));
                o.put("removable", v.isRemovable());
                result.put(o);
            }
        } catch (JSONException | RuntimeException e) {
            Log.w(TAG, "Listing storage volumes failed", e);
        }
        return result.toString();
    }

    private static File volumeDirectory(StorageVolume v) {
        if (Build.VERSION.SDK_INT >= 30) {
            return v.getDirectory();
        }
        if (v.isPrimary()) {
            return Environment.getExternalStorageDirectory();
        }
        String uuid = v.getUuid();
        return uuid == null ? null : new File("/storage/" + uuid);
    }

    /** The shared Download folder, where received files go. */
    public String downloadDir() {
        return Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
                .getAbsolutePath();
    }

    /** "versionName\nversionCode" of the installed APK. */
    public String appVersion() {
        try {
            PackageInfo info = getPackageManager().getPackageInfo(getPackageName(), 0);
            long code = Build.VERSION.SDK_INT >= 28 ? info.getLongVersionCode() : info.versionCode;
            return info.versionName + "\n" + code;
        } catch (PackageManager.NameNotFoundException e) {
            return null;
        }
    }

    // ---- Updates (only the GitHub build has a working Updater) ----

    public boolean updaterAvailable() {
        return Updater.available();
    }

    /** Fetches version.json; null on errors. Blocks: call off the UI thread. */
    public String updateFetch(String url) {
        return Updater.fetch(url);
    }

    /**
     * Downloads the APK into the cache and checks it. Returns its path, or
     * "!" and an error message. Blocks: call off the UI thread.
     */
    public String updateDownload(String url, String sha256) {
        File dest = new File(getCacheDir(), "update.apk");
        String error = Updater.download(url, sha256, dest);
        return error == null ? dest.getAbsolutePath() : "!" + error;
    }

    /** 0 started (Android asks the user), 1 permission screen opened, 2 failed. */
    public int updateInstall(String path) {
        return Updater.install(this, path);
    }

    /** The installer's last error or cancellation, once; null if none. */
    public String updateStatus() {
        return Updater.takeStatus();
    }

    /** The app's private folder for settings. */
    /** The language of the system, as a tag such as "de-DE". */
    public String systemLanguage() {
        return Locale.getDefault().toLanguageTag();
    }

    public String filesDir() {
        return getFilesDir().getAbsolutePath();
    }

    /**
     * Opens a web page in the browser. Returns false if there is none, as
     * on many TV boxes; the app then shows the address as a QR code.
     */
    public boolean openUrl(String url) {
        Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
        intent.addCategory(Intent.CATEGORY_BROWSABLE);
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        return launch(intent);
    }

    /** A folder for temporary files, e.g. zip files being sent. */
    public String cacheDir() {
        return getCacheDir().getAbsolutePath();
    }

    /** Tells the media store about a received file, so galleries show it. */
    public void scanFile(String path) {
        MediaScannerConnection.scanFile(this, new String[] { path }, null, null);
    }

    // ---- Shared files and text ----

    private void handleIntent(Intent intent) {
        if (intent == null || intent.getAction() == null) {
            return;
        }
        String action = intent.getAction();
        if (Intent.ACTION_VIEW.equals(action) && intent.getData() != null) {
            // wormhole-transfer:<code> links, e.g. from a scanned QR code.
            publish(json("code", intent.getData().toString()));
            return;
        }
        if (!Intent.ACTION_SEND.equals(action) && !Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            return;
        }
        List<Uri> uris = sharedUris(intent);
        if (uris.isEmpty()) {
            CharSequence text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
            if (text != null && text.length() > 0) {
                publish(json("text", text.toString()));
            }
            return;
        }
        synchronized (lock) {
            sharing = true;
            shared = null;
        }
        io.execute(() -> copyShared(uris));
    }

    @SuppressWarnings("deprecation")
    private static List<Uri> sharedUris(Intent intent) {
        List<Uri> uris = new ArrayList<>();
        if (Intent.ACTION_SEND_MULTIPLE.equals(intent.getAction())) {
            ArrayList<Uri> list = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (list != null) {
                for (Uri u : list) {
                    if (u != null) {
                        uris.add(u);
                    }
                }
            }
        } else {
            Uri u = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (u != null) {
                uris.add(u);
            }
        }
        if (uris.isEmpty()) {
            // Some apps put the files only into the ClipData.
            ClipData clip = intent.getClipData();
            for (int i = 0; clip != null && i < clip.getItemCount(); i++) {
                Uri u = clip.getItemAt(i).getUri();
                if (u != null) {
                    uris.add(u);
                }
            }
        }
        return uris;
    }

    /**
     * Copies shared content into the cache, since Rust can only read paths.
     * Each item gets its own folder, so equal names do not collide.
     */
    private void copyShared(List<Uri> uris) {
        File base = new File(getCacheDir(), "shared");
        deleteTree(base);
        JSONArray files = new JSONArray();
        String error = null;
        ContentResolver resolver = getContentResolver();
        for (int i = 0; i < uris.size(); i++) {
            Uri uri = uris.get(i);
            File dir = new File(base, Integer.toString(i));
            File target = new File(dir, safeName(displayName(resolver, uri), i));
            try (InputStream in = resolver.openInputStream(uri)) {
                if (in == null) {
                    throw new IOException("no data");
                }
                if (!dir.mkdirs() && !dir.isDirectory()) {
                    throw new IOException("cannot create " + dir);
                }
                try (OutputStream out = new FileOutputStream(target)) {
                    byte[] buf = new byte[256 * 1024];
                    int n;
                    while ((n = in.read(buf)) > 0) {
                        out.write(buf, 0, n);
                    }
                }
                files.put(target.getAbsolutePath());
            } catch (IOException | SecurityException e) {
                Log.w(TAG, "Copying " + uri + " failed", e);
                error = e.toString();
            }
        }
        JSONObject o = new JSONObject();
        try {
            o.put("files", files);
            if (error != null) {
                o.put("error", error);
            }
        } catch (JSONException e) {
            // Cannot happen with these values.
        }
        synchronized (lock) {
            sharing = false;
        }
        publish(o.toString());
    }

    private static String displayName(ContentResolver resolver, Uri uri) {
        if ("file".equals(uri.getScheme())) {
            return uri.getLastPathSegment();
        }
        try (Cursor c = resolver.query(uri, new String[] { OpenableColumns.DISPLAY_NAME },
                null, null, null)) {
            if (c != null && c.moveToFirst() && !c.isNull(0)) {
                return c.getString(0);
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "No display name for " + uri, e);
        }
        return uri.getLastPathSegment();
    }

    private static String safeName(String name, int index) {
        if (name != null) {
            name = name.replaceAll("[/\\\\\\x00]", "_").trim();
        }
        if (name == null || name.isEmpty() || name.equals(".") || name.equals("..")) {
            return "shared-" + (index + 1);
        }
        return name;
    }

    private static void deleteTree(File f) {
        File[] children = f.listFiles();
        if (children != null) {
            for (File c : children) {
                deleteTree(c);
            }
        }
        // Best effort: leftovers only take cache space.
        //noinspection ResultOfMethodCallIgnored
        f.delete();
    }

    private static String json(String key, String value) {
        JSONObject o = new JSONObject();
        try {
            o.put(key, value);
        } catch (JSONException e) {
            // Cannot happen with a string value.
        }
        return o.toString();
    }

    private void publish(String json) {
        synchronized (lock) {
            shared = json;
        }
    }

    /**
     * Returns what was shared since the last call, as JSON with "files" (and
     * maybe "error"), "text" or "code"; {"busy":true} while files are being
     * copied; null if nothing.
     */
    public String takeShared() {
        synchronized (lock) {
            if (sharing) {
                return "{\"busy\":true}";
            }
            String s = shared;
            shared = null;
            return s;
        }
    }

    // ---- Camera ----

    public boolean hasCamera() {
        return getPackageManager().hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY);
    }

    /**
     * Starts the camera for QR scanning, asking for the permission first if
     * needed. Returns the state, as cameraState() does.
     */
    public int startCamera() {
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            cameraPermissionPending = true;
            runOnUiThread(() -> requestPermissions(
                    new String[] { Manifest.permission.CAMERA }, REQUEST_CAMERA));
            return QrCamera.WAITING;
        }
        QrCamera c = camera();
        c.start();
        return c.state();
    }

    private QrCamera camera() {
        synchronized (lock) {
            if (camera == null) {
                camera = new QrCamera(this);
            }
            return camera;
        }
    }

    /** QrCamera.STOPPED, WAITING, RUNNING, FAILED or DENIED. */
    public int cameraState() {
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            return cameraPermissionPending ? QrCamera.WAITING : QrCamera.DENIED;
        }
        QrCamera c = camera;
        return c == null ? QrCamera.STOPPED : c.state();
    }

    /**
     * The newest camera frame since the last call, or null: a 12-byte header
     * (width, height, clockwise rotation in degrees, big-endian ints), then
     * width * height luminance bytes.
     */
    public byte[] takeCameraFrame() {
        QrCamera c = camera;
        return c == null ? null : c.takeFrame();
    }

    public void stopCamera() {
        QrCamera c = camera;
        if (c != null) {
            c.stop();
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions,
            int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        boolean granted = grantResults.length > 0
                && grantResults[0] == PackageManager.PERMISSION_GRANTED;
        if (requestCode == REQUEST_CAMERA) {
            cameraPermissionPending = false;
            if (granted) {
                camera().start();
            }
        }
    }

    // ---- Foreground service ----

    /**
     * Keeps the app running during a transfer, with a notification showing
     * its progress (percent, or -1 if unknown).
     */
    public void transferStarted(String title, String text, int percent) {
        if (Build.VERSION.SDK_INT >= 33
                && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED) {
            runOnUiThread(() -> requestPermissions(
                    new String[] { Manifest.permission.POST_NOTIFICATIONS },
                    REQUEST_NOTIFICATIONS));
        }
        TransferService.start(this, title, text, percent);
    }

    public void transferProgress(String title, String text, int percent) {
        TransferService.update(title, text, percent);
    }

    public void transferFinished() {
        TransferService.stop(this);
    }
}
