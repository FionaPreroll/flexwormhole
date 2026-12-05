// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.flexwormhole;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;
import android.util.Log;

/**
 * Keeps the process running while a transfer is in progress, also when the
 * app is in the background, and shows the progress as a notification. The
 * transfer itself runs in Rust; this service only holds the notification,
 * a wake lock and a Wi-Fi lock.
 */
public class TransferService extends Service {
    private static final String TAG = "Flexwormhole";
    private static final String CHANNEL = "transfers";
    private static final int NOTIFICATION_ID = 1;

    private static volatile TransferService running;
    private static volatile String title = "";
    private static volatile String text = "";
    private static volatile int percent = -1;

    private PowerManager.WakeLock wakeLock;
    private WifiManager.WifiLock wifiLock;

    static void start(Context context, String title, String text, int percent) {
        TransferService.title = title;
        TransferService.text = text;
        TransferService.percent = percent;
        Intent intent = new Intent(context, TransferService.class);
        try {
            context.startForegroundService(intent);
        } catch (RuntimeException e) {
            // E.g. ForegroundServiceStartNotAllowedException in the background.
            Log.w(TAG, "Cannot start the transfer service", e);
        }
    }

    static void update(String title, String text, int percent) {
        TransferService.title = title;
        TransferService.text = text;
        TransferService.percent = percent;
        TransferService s = running;
        if (s != null) {
            s.notifyProgress();
        }
    }

    static void stop(Context context) {
        context.stopService(new Intent(context, TransferService.class));
    }

    @Override
    public void onCreate() {
        super.onCreate();
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL,
                getString(R.string.channel_transfers), NotificationManager.IMPORTANCE_LOW));
        PowerManager pm = getSystemService(PowerManager.class);
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "flexwormhole:transfer");
        wakeLock.setReferenceCounted(false);
        WifiManager wm = getApplicationContext().getSystemService(WifiManager.class);
        if (wm != null) {
            wifiLock = wm.createWifiLock(Build.VERSION.SDK_INT >= 29
                    ? WifiManager.WIFI_MODE_FULL_LOW_LATENCY
                    : wifiModeHighPerf(), "flexwormhole:transfer");
            wifiLock.setReferenceCounted(false);
        }
    }

    @SuppressWarnings("deprecation")
    private static int wifiModeHighPerf() {
        return WifiManager.WIFI_MODE_FULL_HIGH_PERF;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        Notification n = build();
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
            } else {
                startForeground(NOTIFICATION_ID, n);
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "Cannot run in the foreground", e);
            stopSelf();
            return START_NOT_STICKY;
        }
        // At most a day; a transfer that hangs must not drain the battery.
        wakeLock.acquire(24 * 60 * 60 * 1000L);
        if (wifiLock != null) {
            wifiLock.acquire();
        }
        running = this;
        return START_NOT_STICKY;
    }

    @Override
    public void onDestroy() {
        running = null;
        if (wakeLock.isHeld()) {
            wakeLock.release();
        }
        if (wifiLock != null && wifiLock.isHeld()) {
            wifiLock.release();
        }
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    private void notifyProgress() {
        getSystemService(NotificationManager.class).notify(NOTIFICATION_ID, build());
    }

    private Notification build() {
        Intent open = new Intent(this, MainActivity.class)
                .setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
        PendingIntent content = PendingIntent.getActivity(this, 0, open,
                PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder b = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_download)
                .setContentTitle(title)
                .setContentText(text)
                .setContentIntent(content)
                .setOngoing(true)
                .setOnlyAlertOnce(true);
        if (percent >= 0) {
            b.setProgress(100, percent, false);
        } else {
            b.setProgress(0, 0, true);
        }
        return b.build();
    }
}
