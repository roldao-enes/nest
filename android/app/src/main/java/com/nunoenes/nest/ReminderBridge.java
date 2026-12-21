// SPDX-License-Identifier: GPL-3.0-or-later
package com.nunoenes.nest;

import android.Manifest;
import android.app.Activity;
import android.app.AlarmManager;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import java.util.HashSet;
import java.util.Set;

final class ReminderBridge {
    static final String CHANNEL_ID = "nest-reminders";
    static final String ID_PREFIX = "nest-event-";
    private static final String PREFS = "nest-reminders";
    private static final String IDS = "ids";
    private static final int REQUEST_NOTIFICATIONS = 9137;
    private static Activity activity;

    private ReminderBridge() {}

    static void initialize(Activity owner) {
        activity = owner;
    }

    static int permissionStatus() {
        if (activity == null) {
            return 2;
        }
        if (Build.VERSION.SDK_INT >= 31) {
            AlarmManager alarms = (AlarmManager) activity.getSystemService(Context.ALARM_SERVICE);
            if (alarms == null || !alarms.canScheduleExactAlarms()) {
                return 2;
            }
        }
        if (Build.VERSION.SDK_INT >= 33
                && activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                    != PackageManager.PERMISSION_GRANTED) {
            activity.requestPermissions(
                    new String[] {Manifest.permission.POST_NOTIFICATIONS},
                    REQUEST_NOTIFICATIONS);
            return 1;
        }
        ensureChannel(activity);
        return 0;
    }

    static void schedule(String id, long triggerMs, String title) {
        if (activity == null) {
            throw new IllegalStateException("ReminderBridge is not initialized");
        }
        ensureChannel(activity);
        Intent intent = new Intent(activity, ReminderReceiver.class)
                .setAction(id)
                .putExtra(ReminderReceiver.EXTRA_ID, id)
                .putExtra(ReminderReceiver.EXTRA_TITLE, title);
        PendingIntent pending = PendingIntent.getBroadcast(
                activity,
                id.hashCode(),
                intent,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        AlarmManager alarms = (AlarmManager) activity.getSystemService(Context.ALARM_SERVICE);
        if (alarms == null) {
            throw new IllegalStateException("AlarmManager unavailable");
        }
        alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerMs, pending);
        remember(activity, id);
    }

    static void cancel(String id) {
        if (activity == null) {
            return;
        }
        Context context = activity;
        Intent intent = new Intent(context, ReminderReceiver.class).setAction(id);
        PendingIntent pending = PendingIntent.getBroadcast(
                context,
                id.hashCode(),
                intent,
                PendingIntent.FLAG_NO_CREATE | PendingIntent.FLAG_IMMUTABLE);
        if (pending != null) {
            AlarmManager alarms = (AlarmManager) context.getSystemService(Context.ALARM_SERVICE);
            if (alarms != null) {
                alarms.cancel(pending);
            }
            pending.cancel();
        }
        forget(context, id);
    }

    static void cancelAll() {
        if (activity == null) {
            return;
        }
        Context context = activity;
        Set<String> ids = new HashSet<>(
                context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                        .getStringSet(IDS, new HashSet<>()));
        for (String id : ids) {
            cancel(id);
        }
    }

    static void ensureChannel(Context context) {
        if (Build.VERSION.SDK_INT < 26) {
            return;
        }
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager != null) {
            manager.createNotificationChannel(new NotificationChannel(
                    CHANNEL_ID, "Event reminders", NotificationManager.IMPORTANCE_DEFAULT));
        }
    }

    private static void remember(Context context, String id) {
        Set<String> ids = new HashSet<>(
                context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                        .getStringSet(IDS, new HashSet<>()));
        ids.add(id);
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .edit().putStringSet(IDS, ids).apply();
    }

    private static void forget(Context context, String id) {
        Set<String> ids = new HashSet<>(
                context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                        .getStringSet(IDS, new HashSet<>()));
        ids.remove(id);
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .edit().putStringSet(IDS, ids).apply();
    }
}
