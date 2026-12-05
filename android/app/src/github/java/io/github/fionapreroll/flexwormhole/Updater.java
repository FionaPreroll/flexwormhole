// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.flexwormhole;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import android.util.Log;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;

/**
 * The opt-in updater of the GitHub build: fetches version.json and the APK
 * from the project's GitHub releases, checks the SHA-256 and hands the APK
 * to Android's installer, which asks the user. Only in the "github" flavor;
 * F-Droid and Play builds get the stand-in from src/noupdate.
 *
 * The Rust side decides when to check (only after the user turned it on)
 * and calls these through MainActivity on a background thread, except
 * install(), which runs on the UI thread.
 */
final class Updater {
    private static final String TAG = "Flexwormhole";
    static final String ACTION_INSTALL_STATUS =
            "io.github.fionapreroll.flexwormhole.INSTALL_STATUS";

    static final int INSTALL_STARTED = 0;
    static final int INSTALL_NEEDS_PERMISSION = 1;
    static final int INSTALL_FAILED = 2;

    /** Last result from the installer, for the Rust side; null if none. */
    private static volatile String lastStatus;

    private Updater() {}

    static boolean available() {
        return true;
    }

    /** GETs a small text file, such as version.json; null on errors. */
    static String fetch(String url) {
        try {
            HttpURLConnection c = open(url);
            try (InputStream in = c.getInputStream()) {
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                byte[] buf = new byte[8192];
                int n;
                while ((n = in.read(buf)) > 0) {
                    out.write(buf, 0, n);
                    if (out.size() > 256 * 1024) {
                        throw new IOException("Response too large");
                    }
                }
                return new String(out.toByteArray(), StandardCharsets.UTF_8);
            } finally {
                c.disconnect();
            }
        } catch (IOException e) {
            Log.i(TAG, "Update check failed: " + url, e);
            return null;
        }
    }

    /**
     * Downloads the APK to dest and checks its SHA-256 (hex). Returns null
     * on success, otherwise a short error message.
     */
    static String download(String url, String sha256, File dest) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            HttpURLConnection c = open(url);
            try (InputStream in = c.getInputStream();
                    OutputStream out = new FileOutputStream(dest)) {
                byte[] buf = new byte[64 * 1024];
                int n;
                while ((n = in.read(buf)) > 0) {
                    out.write(buf, 0, n);
                    digest.update(buf, 0, n);
                }
            } finally {
                c.disconnect();
            }
            String actual = hex(digest.digest());
            if (!actual.equalsIgnoreCase(sha256.trim())) {
                dest.delete();
                return "Prüfsumme stimmt nicht";
            }
            return null;
        } catch (IOException | NoSuchAlgorithmException e) {
            Log.i(TAG, "Update download failed", e);
            dest.delete();
            return "Download fehlgeschlagen: " + e.getMessage();
        }
    }

    /**
     * Starts installing the APK. Android asks the user to confirm; the
     * first time, the user must also allow installing apps from this app,
     * for which this opens the system screen.
     */
    static int install(Activity activity, String path) {
        if (!activity.getPackageManager().canRequestPackageInstalls()) {
            try {
                activity.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                        Uri.parse("package:" + activity.getPackageName())));
            } catch (RuntimeException e) {
                Log.i(TAG, "Cannot open the unknown sources screen", e);
            }
            return INSTALL_NEEDS_PERMISSION;
        }
        File apk = new File(path);
        lastStatus = null;
        try {
            PackageInstaller installer = activity.getPackageManager().getPackageInstaller();
            PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(
                    PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            params.setAppPackageName(activity.getPackageName());
            params.setSize(apk.length());
            int id = installer.createSession(params);
            try (PackageInstaller.Session session = installer.openSession(id)) {
                try (InputStream in = new FileInputStream(apk);
                        OutputStream out = session.openWrite("base.apk", 0, apk.length())) {
                    byte[] buf = new byte[64 * 1024];
                    int n;
                    while ((n = in.read(buf)) > 0) {
                        out.write(buf, 0, n);
                    }
                    session.fsync(out);
                }
                Intent status = new Intent(activity, MainActivity.class)
                        .setAction(ACTION_INSTALL_STATUS);
                int flags = PendingIntent.FLAG_UPDATE_CURRENT;
                if (Build.VERSION.SDK_INT >= 31) {
                    // The installer adds the status as extras.
                    flags |= PendingIntent.FLAG_MUTABLE;
                }
                PendingIntent pending = PendingIntent.getActivity(activity, 0, status, flags);
                session.commit(pending.getIntentSender());
            }
            return INSTALL_STARTED;
        } catch (IOException | RuntimeException e) {
            Log.w(TAG, "Update install failed", e);
            lastStatus = "Installation fehlgeschlagen: " + e.getMessage();
            return INSTALL_FAILED;
        }
    }

    /**
     * Handles the installer's answer, delivered to MainActivity. Returns
     * false if the intent is not about an update.
     */
    static boolean onStatus(Activity activity, Intent intent) {
        if (intent == null || !ACTION_INSTALL_STATUS.equals(intent.getAction())) {
            return false;
        }
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS,
                PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent confirm = intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (confirm != null) {
                activity.startActivity(confirm);
            }
        } else if (status != PackageInstaller.STATUS_SUCCESS) {
            String msg = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
            lastStatus = status == PackageInstaller.STATUS_FAILURE_ABORTED
                    ? "Installation abgebrochen"
                    : "Installation fehlgeschlagen" + (msg == null ? "" : ": " + msg);
        }
        return true;
    }

    /** The installer's last error or cancellation, once; null if none. */
    static String takeStatus() {
        String s = lastStatus;
        lastStatus = null;
        return s;
    }

    private static HttpURLConnection open(String url) throws IOException {
        // Follows redirects by hand (GitHub sends release downloads on to
        // another host), allowing only https and a few hops.
        for (int hops = 0; hops < 5; hops++) {
            HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
            c.setConnectTimeout(15000);
            c.setReadTimeout(30000);
            c.setInstanceFollowRedirects(false);
            c.setRequestProperty("User-Agent", "Flexwormhole-Updater");
            int code = c.getResponseCode();
            if (code >= 300 && code < 400) {
                String next = c.getHeaderField("Location");
                c.disconnect();
                if (next == null || !next.startsWith("https://")) {
                    throw new IOException("Bad redirect");
                }
                url = next;
                continue;
            }
            if (code != 200) {
                c.disconnect();
                throw new IOException("HTTP " + code);
            }
            return c;
        }
        throw new IOException("Too many redirects");
    }

    private static String hex(byte[] bytes) {
        StringBuilder sb = new StringBuilder();
        for (byte b : bytes) {
            sb.append(String.format("%02x", b));
        }
        return sb.toString();
    }
}
