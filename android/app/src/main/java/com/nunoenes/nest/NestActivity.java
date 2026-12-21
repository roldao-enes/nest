// SPDX-License-Identifier: GPL-3.0-or-later
package com.nunoenes.nest;

import android.app.NativeActivity;

public final class NestActivity extends NativeActivity {
    @Override
    protected void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        ReminderBridge.initialize(this);
    }

    @Override
    protected void onResume() {
        super.onResume();
        notifyRustForeground();
    }

    private static native void notifyRustForeground();
}
