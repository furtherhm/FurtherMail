#import <AppKit/AppKit.h>
#import <UserNotifications/UserNotifications.h>

extern void furthermail_open_mail(int64_t mailID);
extern void furthermail_notification_error(const char *message);

@interface FurtherMailDelegate : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation FurtherMailDelegate
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))complete {
    complete(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList);
}

- (void)userNotificationCenter:(UNUserNotificationCenter *)center
 didReceiveNotificationResponse:(UNNotificationResponse *)response
          withCompletionHandler:(void (^)(void))complete {
    if ([response.actionIdentifier isEqual:UNNotificationDefaultActionIdentifier]) {
        NSNumber *mailID = response.notification.request.content.userInfo[@"mailID"];
        dispatch_async(dispatch_get_main_queue(), ^{ furthermail_open_mail(mailID.longLongValue); });
    }
    complete();
}
@end

bool furthermail_init_notifications(void) {
    // The user notification center requires an application bundle.
    if (!NSBundle.mainBundle.bundleIdentifier) return false;
    static FurtherMailDelegate *delegate;
    delegate = [FurtherMailDelegate new];
    UNUserNotificationCenter.currentNotificationCenter.delegate = delegate;
    return true;
}

void furthermail_notify(const char *title, const char *body, int64_t mailID) {
    @autoreleasepool {
        UNMutableNotificationContent *content = [UNMutableNotificationContent new];
        content.title = @(title);
        content.body = @(body);
        content.userInfo = @{@"mailID": @(mailID)};
        UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
        [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert
            completionHandler:^(BOOL granted, NSError *error) {
                if (!granted || error) {
                    furthermail_notification_error(error ? error.localizedDescription.UTF8String :
                        "请在系统设置中允许 FurtherMail 发送通知");
                    return;
                }
                UNNotificationRequest *request = [UNNotificationRequest
                    requestWithIdentifier:NSUUID.UUID.UUIDString content:content trigger:nil];
                [center addNotificationRequest:request withCompletionHandler:^(NSError *failure) {
                    if (failure) furthermail_notification_error(failure.localizedDescription.UTF8String);
                }];
            }];
    }
}

unsigned furthermail_local_minutes(void) {
    @autoreleasepool {
        NSDateComponents *time = [NSCalendar.currentCalendar
            components:NSCalendarUnitHour | NSCalendarUnitMinute fromDate:NSDate.date];
        return (unsigned)(time.hour * 60 + time.minute);
    }
}

void furthermail_files(void *context, void (*append)(void *, const char *)) {
    // Called synchronously from the Rust command worker.
    dispatch_sync(dispatch_get_main_queue(), ^{
        NSDictionary *options = @{NSPasteboardURLReadingFileURLsOnlyKey: @YES};
        for (NSURL *url in [NSPasteboard.generalPasteboard
             readObjectsForClasses:@[NSURL.class] options:options]) {
            if (url.fileSystemRepresentation) append(context, url.fileSystemRepresentation);
        }
    });
}
