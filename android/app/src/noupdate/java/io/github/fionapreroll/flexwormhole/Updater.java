// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.flexwormhole;

import android.app.Activity;
import android.content.Intent;

import java.io.File;

/**
 * Stand-in for the updater in the F-Droid and Play builds: the stores
 * update the app, so this build contains no code that downloads or
 * installs APKs. The real one is in src/github.
 */
final class Updater {
    static final int INSTALL_FAILED = 2;

    private Updater() {}

    static boolean available() {
        return false;
    }

    static String fetch(String url) {
        return null;
    }

    static String download(String url, String sha256, File dest) {
        return "Nicht verfügbar";
    }

    static int install(Activity activity, String path) {
        return INSTALL_FAILED;
    }

    static boolean onStatus(Activity activity, Intent intent) {
        return false;
    }

    static String takeStatus() {
        return null;
    }
}
