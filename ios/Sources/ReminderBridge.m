// SPDX-License-Identifier: GPL-3.0-or-later
#import <Foundation/Foundation.h>
#import <UIKit/UIKit.h>
#import <UserNotifications/UserNotifications.h>

extern void nest_ui_foreground(void);

static NSString *NestString(const char *value) {
    return value == NULL ? @"" : [NSString stringWithUTF8String:value];
}

static void NestInstallForegroundObserver(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        [[NSNotificationCenter defaultCenter]
            addObserverForName:UIApplicationDidBecomeActiveNotification
                        object:nil
                         queue:[NSOperationQueue mainQueue]
                    usingBlock:^(__unused NSNotification *note) {
                        nest_ui_foreground();
                    }];
    });
}

int nest_reminders_permission_status(void) {
    NestInstallForegroundObserver();
    __block int status = 1;
    dispatch_semaphore_t semaphore = dispatch_semaphore_create(0);
    [[UNUserNotificationCenter currentNotificationCenter]
        getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
            switch (settings.authorizationStatus) {
                case UNAuthorizationStatusAuthorized:
                case UNAuthorizationStatusProvisional:
                    status = 0;
                    break;
                case UNAuthorizationStatusDenied:
                case UNAuthorizationStatusRestricted:
                    status = 1;
                    break;
                case UNAuthorizationStatusNotDetermined:
                    [[UNUserNotificationCenter currentNotificationCenter]
                        requestAuthorizationWithOptions:(UNAuthorizationOptionAlert |
                                                         UNAuthorizationOptionSound |
                                                         UNAuthorizationOptionBadge)
                                      completionHandler:^(__unused BOOL granted,
                                                          __unused NSError *error) {}];
                    status = 1;
                    break;
            }
            dispatch_semaphore_signal(semaphore);
        }];
    dispatch_semaphore_wait(semaphore, dispatch_time(DISPATCH_TIME_NOW, 500 * NSEC_PER_MSEC));
    return status;
}

int nest_reminders_schedule(const char *identifier, int64_t trigger_ms, const char *title) {
    NSString *requestID = NestString(identifier);
    UNMutableNotificationContent *content = [UNMutableNotificationContent new];
    content.title = NestString(title);
    content.body = @"Upcoming event";
    content.sound = [UNNotificationSound defaultSound];

    NSTimeInterval delay = ((NSTimeInterval)trigger_ms / 1000.0) -
        [[NSDate date] timeIntervalSince1970];
    if (delay <= 0) {
        return 1;
    }
    UNTimeIntervalNotificationTrigger *trigger =
        [UNTimeIntervalNotificationTrigger triggerWithTimeInterval:delay repeats:NO];
    UNNotificationRequest *request =
        [UNNotificationRequest requestWithIdentifier:requestID content:content trigger:trigger];
    __block int result = 1;
    dispatch_semaphore_t semaphore = dispatch_semaphore_create(0);
    [[UNUserNotificationCenter currentNotificationCenter]
        addNotificationRequest:request withCompletionHandler:^(NSError *error) {
            result = error == nil ? 0 : 1;
            dispatch_semaphore_signal(semaphore);
        }];
    dispatch_semaphore_wait(semaphore, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC));
    return result;
}

void nest_reminders_cancel(const char *identifier) {
    NSString *requestID = NestString(identifier);
    UNUserNotificationCenter *center = [UNUserNotificationCenter currentNotificationCenter];
    [center removePendingNotificationRequestsWithIdentifiers:@[requestID]];
    [center removeDeliveredNotificationsWithIdentifiers:@[requestID]];
}

void nest_reminders_cancel_all(void) {
    UNUserNotificationCenter *center = [UNUserNotificationCenter currentNotificationCenter];
    // Nest is the only notification producer in this app, so the SDK's
    // synchronous remove-all calls are both safe and ordered before the next
    // batch of requests is submitted.
    [center removeAllPendingNotificationRequests];
    [center removeAllDeliveredNotifications];
}
