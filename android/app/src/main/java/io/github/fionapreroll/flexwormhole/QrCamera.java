// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.flexwormhole;

import android.content.Context;
import android.graphics.ImageFormat;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Log;
import android.util.Size;
import android.view.Surface;

import java.nio.ByteBuffer;
import java.util.Collections;

/**
 * Delivers grayscale camera frames for QR code scanning. The decoding and
 * the preview happen in Rust, so no preview surface is needed: frames come
 * from an ImageReader and only their luminance plane is kept.
 */
final class QrCamera {
    private static final String TAG = "Flexwormhole";

    static final int STOPPED = 0;
    static final int WAITING = 1;
    static final int RUNNING = 2;
    static final int FAILED = 3;
    static final int DENIED = 4;

    /** Frames at about this size are enough for a QR code on screen. */
    private static final int WANT_WIDTH = 1280;
    private static final int WANT_HEIGHT = 720;

    private final Context context;
    private final Object lock = new Object();
    private HandlerThread thread;
    private Handler handler;
    private CameraDevice device;
    private CameraCaptureSession session;
    private ImageReader reader;
    private int state = STOPPED;
    private int rotation;
    private byte[] frame;

    QrCamera(Context context) {
        this.context = context.getApplicationContext();
    }

    int state() {
        synchronized (lock) {
            return state;
        }
    }

    void start() {
        synchronized (lock) {
            if (state == RUNNING || state == WAITING) {
                return;
            }
            state = WAITING;
            thread = new HandlerThread("qr-camera");
            thread.start();
            handler = new Handler(thread.getLooper());
        }
        handler.post(this::open);
    }

    void stop() {
        synchronized (lock) {
            if (session != null) {
                session.close();
                session = null;
            }
            if (device != null) {
                device.close();
                device = null;
            }
            if (reader != null) {
                reader.close();
                reader = null;
            }
            if (thread != null) {
                thread.quitSafely();
                thread = null;
                handler = null;
            }
            frame = null;
            state = STOPPED;
        }
    }

    byte[] takeFrame() {
        synchronized (lock) {
            byte[] f = frame;
            frame = null;
            return f;
        }
    }

    private void fail(String why, Exception e) {
        Log.w(TAG, "Camera: " + why, e);
        stop();
        synchronized (lock) {
            state = FAILED;
        }
    }

    private void open() {
        CameraManager manager = context.getSystemService(CameraManager.class);
        try {
            String id = pickCamera(manager);
            if (id == null) {
                fail("no camera", null);
                return;
            }
            CameraCharacteristics ch = manager.getCameraCharacteristics(id);
            Integer orientation = ch.get(CameraCharacteristics.SENSOR_ORIENTATION);
            rotation = orientation == null ? 0 : orientation;
            StreamConfigurationMap map = ch.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
            Size size = pickSize(map == null ? null : map.getOutputSizes(ImageFormat.YUV_420_888));
            synchronized (lock) {
                if (handler == null) {
                    return; // stopped meanwhile
                }
                reader = ImageReader.newInstance(size.getWidth(), size.getHeight(),
                        ImageFormat.YUV_420_888, 2);
                reader.setOnImageAvailableListener(this::onImage, handler);
            }
            manager.openCamera(id, new CameraDevice.StateCallback() {
                @Override
                public void onOpened(CameraDevice camera) {
                    synchronized (lock) {
                        if (handler == null) {
                            camera.close();
                            return;
                        }
                        device = camera;
                    }
                    createSession(camera);
                }

                @Override
                public void onDisconnected(CameraDevice camera) {
                    camera.close();
                    stop();
                }

                @Override
                public void onError(CameraDevice camera, int error) {
                    camera.close();
                    fail("device error " + error, null);
                }
            }, handler);
        } catch (CameraAccessException | SecurityException | IllegalArgumentException e) {
            fail("open failed", e);
        }
    }

    private static String pickCamera(CameraManager manager) throws CameraAccessException {
        String first = null;
        for (String id : manager.getCameraIdList()) {
            Integer facing = manager.getCameraCharacteristics(id)
                    .get(CameraCharacteristics.LENS_FACING);
            if (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK) {
                return id;
            }
            if (first == null) {
                first = id;
            }
        }
        return first;
    }

    private static Size pickSize(Size[] sizes) {
        if (sizes == null || sizes.length == 0) {
            return new Size(640, 480);
        }
        Size best = sizes[0];
        long bestScore = Long.MAX_VALUE;
        for (Size s : sizes) {
            long score = Math.abs((long) s.getWidth() * s.getHeight()
                    - (long) WANT_WIDTH * WANT_HEIGHT);
            if (score < bestScore) {
                best = s;
                bestScore = score;
            }
        }
        return best;
    }

    @SuppressWarnings("deprecation") // the replacement needs API 28
    private void createSession(CameraDevice camera) {
        try {
            Surface surface;
            synchronized (lock) {
                if (reader == null) {
                    return;
                }
                surface = reader.getSurface();
            }
            camera.createCaptureSession(Collections.singletonList(surface),
                    new CameraCaptureSession.StateCallback() {
                        @Override
                        public void onConfigured(CameraCaptureSession s) {
                            try {
                                CaptureRequest.Builder b = camera.createCaptureRequest(
                                        CameraDevice.TEMPLATE_PREVIEW);
                                b.addTarget(surface);
                                b.set(CaptureRequest.CONTROL_AF_MODE,
                                        CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE);
                                s.setRepeatingRequest(b.build(), null, handler);
                                synchronized (lock) {
                                    session = s;
                                    state = RUNNING;
                                }
                            } catch (CameraAccessException | IllegalStateException e) {
                                fail("request failed", e);
                            }
                        }

                        @Override
                        public void onConfigureFailed(CameraCaptureSession s) {
                            fail("session failed", null);
                        }
                    }, handler);
        } catch (CameraAccessException | IllegalStateException e) {
            fail("session failed", e);
        }
    }

    private void onImage(ImageReader r) {
        Image image;
        try {
            image = r.acquireLatestImage();
        } catch (IllegalStateException e) {
            return;
        }
        if (image == null) {
            return;
        }
        try {
            int w = image.getWidth();
            int h = image.getHeight();
            Image.Plane y = image.getPlanes()[0];
            ByteBuffer buf = y.getBuffer();
            int rowStride = y.getRowStride();
            int pixelStride = y.getPixelStride();
            byte[] out = new byte[12 + w * h];
            putInt(out, 0, w);
            putInt(out, 4, h);
            putInt(out, 8, rotation);
            if (pixelStride == 1) {
                for (int row = 0; row < h; row++) {
                    buf.position(row * rowStride);
                    buf.get(out, 12 + row * w, w);
                }
            } else {
                for (int row = 0; row < h; row++) {
                    for (int col = 0; col < w; col++) {
                        out[12 + row * w + col] = buf.get(row * rowStride + col * pixelStride);
                    }
                }
            }
            synchronized (lock) {
                frame = out;
            }
        } finally {
            image.close();
        }
    }

    private static void putInt(byte[] b, int at, int v) {
        b[at] = (byte) (v >>> 24);
        b[at + 1] = (byte) (v >>> 16);
        b[at + 2] = (byte) (v >>> 8);
        b[at + 3] = (byte) v;
    }
}
