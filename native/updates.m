#import "bridge.h"
#import <Foundation/Foundation.h>

const char *bd_installed_version(void) {
    NSString *version = [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleShortVersionString"];
    return [version isKindOfClass:NSString.class] ? version.UTF8String : NULL;
}

#if BD_HAS_SPARKLE
#import <Sparkle/Sparkle.h>

typedef NS_ENUM(NSInteger, BDUpdateIntent) {
    BDUpdateBackground,
    BDUpdateManualCheck,
    BDUpdateInstall,
};

@interface BDUpdater : NSObject <SPUUpdaterDelegate, SPUUserDriver>
@property (nonatomic, strong) SPUUpdater *updater;
@property (nonatomic) bd_update_cb callback;
@property (nonatomic) BDUpdateIntent intent;
@property (nonatomic, strong) SUAppcastItem *available;
@property (nonatomic, strong) SUAppcastItem *found;
@property (nonatomic, copy) NSString *queuedInstallVersion;
@end

@implementation BDUpdater

- (void)report:(BDUpdateStatus)status {
    self.callback(status, self.available.displayVersionString.UTF8String);
}

- (void)checkManually {
    if (self.intent != BDUpdateBackground) {
        return;
    }
    if (self.updater.sessionInProgress) {
        // Use the scheduled check already in flight to answer the user.
        self.intent = BDUpdateManualCheck;
        [self report:BDUpdateChecking];
        return;
    }
    if (!self.updater.canCheckForUpdates) {
        return;
    }
    self.intent = BDUpdateManualCheck;
    [self report:BDUpdateChecking];
    [self.updater checkForUpdateInformation];
}

- (void)install {
    if (!self.available || self.intent != BDUpdateBackground) {
        return;
    }
    if (self.updater.sessionInProgress) {
        self.queuedInstallVersion = self.available.versionString;
        [self report:BDUpdateChecking];
        return;
    }
    if (!self.updater.canCheckForUpdates) {
        return;
    }
    self.intent = BDUpdateInstall;
    [self report:BDUpdateChecking];
    [self.updater checkForUpdates];
}

- (void)updater:(SPUUpdater *)updater didFindValidUpdate:(SUAppcastItem *)item {
    self.found = item.informationOnlyUpdate ? nil : item;
}

- (void)updater:(SPUUpdater *)updater didFinishUpdateCycleForUpdateCheck:(SPUUpdateCheck)check
          error:(NSError *)error {
    BDUpdateIntent intent = self.intent;
    SUAppcastItem *found = self.found;
    NSString *queuedInstallVersion = self.queuedInstallVersion;
    self.intent = BDUpdateBackground;
    self.found = nil;
    self.queuedInstallVersion = nil;

    if ([error.domain isEqualToString:SUSparkleErrorDomain] && error.code == SUNoUpdateError) {
        self.available = nil;
        [self report:intent == BDUpdateBackground ? BDUpdateIdle : BDUpdateCurrent];
    } else if (error) {
        NSLog(@"BettererDisplay update failed: %@", error);
        if (intent == BDUpdateInstall) {
            [self report:BDUpdateInstallFailed];
        } else if (intent == BDUpdateManualCheck) {
            [self report:BDUpdateCheckFailed];
        }
    } else {
        self.available = found;
        [self report:found ? BDUpdateAvailable : (intent == BDUpdateBackground ? BDUpdateIdle : BDUpdateCurrent)];
    }

    if ([queuedInstallVersion isEqualToString:self.available.versionString]) {
        // Start after Sparkle has fully returned from finishing its previous cycle.
        dispatch_async(dispatch_get_main_queue(), ^{ [self install]; });
    }
}

- (BOOL)updater:(SPUUpdater *)updater shouldDownloadReleaseNotesForUpdate:(SUAppcastItem *)item {
    return NO;
}

- (void)showUpdateFoundWithAppcastItem:(SUAppcastItem *)item state:(SPUUserUpdateState *)state
                                reply:(void (^)(SPUUserUpdateChoice))reply {
    // A scheduled check only advertises the update. Install the version the user chose.
    self.found = item.informationOnlyUpdate ? nil : item;
    BOOL approved = self.intent == BDUpdateInstall && self.found &&
        [self.available.versionString isEqualToString:item.versionString];
    reply(approved ? SPUUserUpdateChoiceInstall : SPUUserUpdateChoiceDismiss);
}

- (void)showDownloadInitiatedWithCancellation:(void (^)(void))cancellation {
    [self report:BDUpdateDownloading];
}

- (void)showDownloadDidStartExtractingUpdate {
    [self report:BDUpdateInstalling];
}

- (void)showReadyToInstallAndRelaunch:(void (^)(SPUUserUpdateChoice))reply {
    [self report:BDUpdateInstalling];
    // “Update & Restart” already authorized the relaunch.
    reply(SPUUserUpdateChoiceInstall);
}

- (void)showInstallingUpdateWithApplicationTerminated:(BOOL)terminated
                          retryTerminatingApplication:(void (^)(void))retry {
    [self report:BDUpdateInstalling];
}

- (void)showUpdatePermissionRequest:(SPUUpdatePermissionRequest *)request
                             reply:(void (^)(SUUpdatePermissionResponse *))reply {
    // The release bundle explicitly enables automatic checks and omits system profiling.
    reply([[SUUpdatePermissionResponse alloc] initWithAutomaticUpdateChecks:YES sendSystemProfile:NO]);
}

- (void)showUpdateNotFoundWithError:(NSError *)error acknowledgement:(void (^)(void))acknowledge {
    acknowledge();
}

- (void)showUpdaterError:(NSError *)error acknowledgement:(void (^)(void))acknowledge {
    acknowledge();
}

- (void)showUpdateInstalledAndRelaunched:(BOOL)relaunched acknowledgement:(void (^)(void))acknowledge {
    acknowledge();
}

// The panel reports phase changes. Sparkle owns the download and installer UI.
- (void)showUserInitiatedUpdateCheckWithCancellation:(void (^)(void))cancellation {}
- (void)showUpdateReleaseNotesWithDownloadData:(SPUDownloadData *)data {}
- (void)showUpdateReleaseNotesFailedToDownloadWithError:(NSError *)error {}
- (void)showDownloadDidReceiveExpectedContentLength:(uint64_t)length {}
- (void)showDownloadDidReceiveDataOfLength:(uint64_t)length {}
- (void)showExtractionReceivedProgress:(double)progress {}
- (void)dismissUpdateInstallation {}

@end

static BDUpdater *updateDriver;

void bd_update_start(bd_update_cb callback) {
    NSBundle *bundle = NSBundle.mainBundle;
    BDUpdater *driver = [BDUpdater new];
    driver.callback = callback;
    driver.updater = [[SPUUpdater alloc] initWithHostBundle:bundle applicationBundle:bundle
                                                userDriver:driver delegate:driver];
    NSError *error = nil;
    if (![driver.updater startUpdater:&error]) {
        NSLog(@"BettererDisplay couldn't start the updater: %@", error);
        driver.updater = nil;
        [driver report:BDUpdateUnavailable];
        return;
    }

    updateDriver = driver;
    [driver report:BDUpdateIdle];
    if (driver.updater.automaticallyChecksForUpdates) {
        [driver.updater checkForUpdatesInBackground];
    }
}

void bd_update_check(void) {
    [updateDriver checkManually];
}

void bd_update_install(void) {
    [updateDriver install];
}

#else

void bd_update_start(bd_update_cb callback) { callback(BDUpdateUnavailable, NULL); }
void bd_update_check(void) {}
void bd_update_install(void) {}

#endif
