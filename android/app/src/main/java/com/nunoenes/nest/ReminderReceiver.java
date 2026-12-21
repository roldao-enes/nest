// SPDX-License-Identifier: GPL-3.0-or-later
package com.nunoenes.nest;

import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.app.Notification;

public final class ReminderReceiver extends BroadcastReceiver {
    static final String EXTRA_ID = "id";
    static final String EXTRA_TITLE = "title";

    @Override
    public void onReceive(Context context, Intent intent) {
        ReminderBridge.ensureChannel(context);
        Intent launch = context.getPackageManager()
                .getLaunchIntentForPackage(context.getPackageName());
        PendingIntent content = launch == null ? null : PendingIntent.getActivity(
                context, 0, launch,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder notification = new Notification.Builder(
                context, ReminderBridge.CHANNEL_ID)
                .setSmallIcon(com.nunoenes.nest.R.mipmap.ic_launcher)
                .setContentTitle(intent.getStringExtra(EXTRA_TITLE))
                .setContentText("Upcoming event")
                .setAutoCancel(true)
                .setPriority(Notification.PRIORITY_DEFAULT);
        if (content != null) {
            notification.setContentIntent(content);
        }
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager != null) {
            String id = intent.getStringExtra(EXTRA_ID);
            manager.notify(id == null ? 0 : id.hashCode(), notification.build());
        }
    }
}
