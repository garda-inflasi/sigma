use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use garda_sdk::application::api_client::ApiClient;
use garda_sdk::application::session_manager::SessionManager;
use garda_sdk::application::sync_queue::SyncQueue;
use garda_sdk::application::usecases::accept_code_of_conduct::AcceptCodeOfConduct;
use garda_sdk::application::usecases::activate_account::ActivateAccount;
use garda_sdk::application::usecases::add_conflict_note::AddConflictNote;
use garda_sdk::application::usecases::change_password::ChangePassword;
use garda_sdk::application::usecases::change_price::ChangePrice;
use garda_sdk::application::usecases::check_app_version::CheckAppVersion;
use garda_sdk::application::usecases::complete_task::CompleteTask;
use garda_sdk::application::usecases::confirm_two_factor::ConfirmTwoFactor;
use garda_sdk::application::usecases::create_backup_codes::CreateBackupCodes;
use garda_sdk::application::usecases::disable_two_factor::DisableTwoFactor;
use garda_sdk::application::usecases::erase_local_data::EraseLocalData;
use garda_sdk::application::usecases::load_activity::LoadActivity;
use garda_sdk::application::usecases::load_code_of_conduct::LoadCodeOfConduct;
use garda_sdk::application::usecases::load_entry_detail::LoadEntryDetail;
use garda_sdk::application::usecases::load_history::LoadHistory;
use garda_sdk::application::usecases::load_my_tasks::LoadMyTasks;
use garda_sdk::application::usecases::load_performance::LoadPerformance;
use garda_sdk::application::usecases::load_photo::LoadPhoto;
use garda_sdk::application::usecases::load_profile::LoadProfile;
use garda_sdk::application::usecases::load_reference_data::LoadReferenceData;
use garda_sdk::application::usecases::load_sessions::LoadSessions;
use garda_sdk::application::usecases::load_sign_in_history::LoadSignInHistory;
use garda_sdk::application::usecases::load_task_detail::LoadTaskDetail;
use garda_sdk::application::usecases::open_storage::OpenStorage;
use garda_sdk::application::usecases::register_push_token::RegisterPushToken;
use garda_sdk::application::usecases::remove_push_token::RemovePushToken;
use garda_sdk::application::usecases::request_password_reset::RequestPasswordReset;
use garda_sdk::application::usecases::reset_password::ResetPassword;
use garda_sdk::application::usecases::restore_session::RestoreSession;
use garda_sdk::application::usecases::revoke_other_sessions::RevokeOtherSessions;
use garda_sdk::application::usecases::revoke_session::RevokeSession;
use garda_sdk::application::usecases::save_price::SavePrice;
use garda_sdk::application::usecases::set_up_two_factor::SetUpTwoFactor;
use garda_sdk::application::usecases::sign_in::SignIn;
use garda_sdk::application::usecases::sign_in_with_google::SignInWithGoogle;
use garda_sdk::application::usecases::sign_out::SignOut;
use garda_sdk::application::usecases::sign_out_everywhere::SignOutEverywhere;
use garda_sdk::application::usecases::start_google_sign_in::StartGoogleSignIn;
use garda_sdk::application::usecases::sync_now::SyncNow;
use garda_sdk::application::usecases::update_profile::UpdateProfile;
use garda_sdk::application::usecases::verify_two_factor::VerifyTwoFactor;
use garda_sdk::application::usecases::watch_sync_queue::WatchSyncQueue;
use garda_sdk::domain::error::SdkError;
use garda_sdk_adapters::preferences::FilePreferences;
use garda_sdk_adapters::storage::{SqliteStorageFactory, installation_id};
use garda_sdk_adapters::system::{SystemClock, SystemRandom};
use garda_sdk_adapters::transport::{HttpConfig, HttpTransport};

use crate::event_hub::EventHub;
use crate::queue_hub::QueueHub;

const PLATFORM: &str = if cfg!(target_os = "ios") { "ios" } else { "android" };

/// Use cases wired to their real adapters.
pub struct Composition {
    pub events: Arc<EventHub>,
    pub check_app_version: CheckAppVersion,
    pub restore_session: RestoreSession,
    pub sign_in: SignIn,
    pub verify_two_factor: VerifyTwoFactor,
    pub request_password_reset: RequestPasswordReset,
    pub reset_password: ResetPassword,
    pub activate_account: ActivateAccount,
    pub change_password: ChangePassword,
    pub set_up_two_factor: SetUpTwoFactor,
    pub confirm_two_factor: ConfirmTwoFactor,
    pub sign_out: SignOut,
    pub sign_out_everywhere: SignOutEverywhere,
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
    pub queue_hub: QueueHub,
    pub accept_code_of_conduct: AcceptCodeOfConduct,
    pub add_conflict_note: AddConflictNote,
    pub change_price: ChangePrice,
    pub complete_task: CompleteTask,
    pub load_code_of_conduct: LoadCodeOfConduct,
    pub load_my_tasks: LoadMyTasks,
    pub load_profile: LoadProfile,
    pub load_reference_data: Arc<LoadReferenceData>,
    pub load_task_detail: LoadTaskDetail,
    pub save_price: SavePrice,
    pub sync_now: SyncNow,
    pub watch_sync_queue: WatchSyncQueue,
    pub create_backup_codes: CreateBackupCodes,
    pub disable_two_factor: DisableTwoFactor,
    pub erase_local_data: EraseLocalData,
    pub load_activity: LoadActivity,
    pub load_entry_detail: LoadEntryDetail,
    pub load_history: LoadHistory,
    pub load_performance: LoadPerformance,
    pub load_photo: LoadPhoto,
    pub load_sessions: LoadSessions,
    pub load_sign_in_history: LoadSignInHistory,
    pub register_push_token: RegisterPushToken,
    pub remove_push_token: RemovePushToken,
    pub revoke_other_sessions: RevokeOtherSessions,
    pub revoke_session: RevokeSession,
    pub sign_in_with_google: SignInWithGoogle,
    pub start_google_sign_in: StartGoogleSignIn,
    pub update_profile: UpdateProfile,
}

/// What Dart knows about this install.
#[derive(Debug)]
pub struct Install {
    pub base_url: String,
    /// The app's private folder.
    pub folder: String,
    pub app_version: String,
    pub device_name: Option<String>,
}

static SHARED: Mutex<Option<Arc<Composition>>> = Mutex::new(None);

impl Composition {
    pub fn shared(install: Install) -> Result<Arc<Self>, SdkError> {
        let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(composition) = &*shared {
            return Ok(composition.clone());
        }
        let composition = Arc::new(Self::new(install)?);
        *shared = Some(composition.clone());
        Ok(composition)
    }

    fn new(install: Install) -> Result<Self, SdkError> {
        let Install {
            base_url,
            folder,
            app_version,
            device_name,
        } = install;
        let device_id = installation_id(Path::new(&folder))?;
        let http = HttpTransport::new(&HttpConfig {
            base_url,
            app_version: app_version.clone(),
            platform: PLATFORM,
            device_id,
        })?;
        let events = Arc::new(EventHub::default());
        let preferences = Arc::new(FilePreferences::new(folder.clone().into()));
        let client = Arc::new(ApiClient::new(
            Arc::new(http),
            Arc::new(SystemClock),
            Arc::new(SystemRandom),
            events.clone(),
        ));
        let storage = OpenStorage::new(
            Arc::new(SqliteStorageFactory(folder.into())),
            Arc::new(SystemRandom),
        );
        let sessions = Arc::new(SessionManager::new(
            client.clone(),
            Arc::new(SystemClock),
            preferences.clone(),
            events.clone(),
            Arc::new(storage),
        ));
        let queue_hub = QueueHub::default();
        let queue = Arc::new(SyncQueue::new(Arc::new(queue_hub.clone())));
        let clock = Arc::new(SystemClock);
        let load_reference_data = Arc::new(LoadReferenceData::new(sessions.clone(), clock.clone()));
        Ok(Self {
            create_backup_codes: CreateBackupCodes {
                sessions: sessions.clone(),
            },
            disable_two_factor: DisableTwoFactor {
                sessions: sessions.clone(),
            },
            erase_local_data: EraseLocalData {
                sessions: sessions.clone(),
            },
            load_activity: LoadActivity {
                sessions: sessions.clone(),
            },
            load_entry_detail: LoadEntryDetail {
                sessions: sessions.clone(),
                queue: queue.clone(),
                clock: clock.clone(),
                reference_data: load_reference_data.clone(),
            },
            load_history: LoadHistory {
                sessions: sessions.clone(),
                queue: queue.clone(),
                clock: clock.clone(),
            },
            load_performance: LoadPerformance {
                sessions: sessions.clone(),
                clock: clock.clone(),
            },
            load_photo: LoadPhoto {
                sessions: sessions.clone(),
                clock: clock.clone(),
            },
            load_sessions: LoadSessions {
                sessions: sessions.clone(),
            },
            load_sign_in_history: LoadSignInHistory {
                sessions: sessions.clone(),
            },
            register_push_token: RegisterPushToken {
                sessions: sessions.clone(),
                preferences: preferences.clone(),
                device_id,
                platform: PLATFORM,
            },
            remove_push_token: RemovePushToken {
                sessions: sessions.clone(),
                preferences: preferences.clone(),
            },
            revoke_other_sessions: RevokeOtherSessions {
                sessions: sessions.clone(),
            },
            revoke_session: RevokeSession {
                sessions: sessions.clone(),
            },
            sign_in_with_google: SignInWithGoogle {
                sessions: sessions.clone(),
                device_name: device_name.clone(),
            },
            start_google_sign_in: StartGoogleSignIn {
                client: client.clone(),
            },
            update_profile: UpdateProfile {
                sessions: sessions.clone(),
                clock: clock.clone(),
            },
            events,
            check_app_version: CheckAppVersion {
                client: client.clone(),
                preferences,
                platform: PLATFORM,
                app_version,
            },
            restore_session: RestoreSession {
                sessions: sessions.clone(),
            },
            sign_in: SignIn {
                sessions: sessions.clone(),
                device_name: device_name.clone(),
            },
            verify_two_factor: VerifyTwoFactor {
                sessions: sessions.clone(),
                device_name: device_name.clone(),
            },
            request_password_reset: RequestPasswordReset {
                client: client.clone(),
            },
            reset_password: ResetPassword { client },
            activate_account: ActivateAccount {
                sessions: sessions.clone(),
                device_name,
            },
            change_password: ChangePassword {
                sessions: sessions.clone(),
            },
            set_up_two_factor: SetUpTwoFactor {
                sessions: sessions.clone(),
            },
            confirm_two_factor: ConfirmTwoFactor {
                sessions: sessions.clone(),
            },
            sign_out: SignOut {
                sessions: sessions.clone(),
                queue: queue.clone(),
            },
            accept_code_of_conduct: AcceptCodeOfConduct {
                sessions: sessions.clone(),
                queue: queue.clone(),
                clock: clock.clone(),
            },
            add_conflict_note: AddConflictNote {
                sessions: sessions.clone(),
                queue: queue.clone(),
            },
            change_price: ChangePrice {
                sessions: sessions.clone(),
                queue: queue.clone(),
            },
            complete_task: CompleteTask {
                sessions: sessions.clone(),
                queue: queue.clone(),
                clock: clock.clone(),
            },
            load_code_of_conduct: LoadCodeOfConduct {
                sessions: sessions.clone(),
                clock: clock.clone(),
            },
            load_my_tasks: LoadMyTasks {
                sessions: sessions.clone(),
                clock: clock.clone(),
            },
            load_profile: LoadProfile {
                sessions: sessions.clone(),
                clock: clock.clone(),
            },
            load_task_detail: LoadTaskDetail {
                sessions: sessions.clone(),
                queue: queue.clone(),
                clock: clock.clone(),
            },
            save_price: SavePrice {
                sessions: sessions.clone(),
                queue: queue.clone(),
                clock: clock.clone(),
                reference_data: load_reference_data.clone(),
            },
            sync_now: SyncNow::new(
                sessions.clone(),
                queue.clone(),
                clock.clone(),
                Arc::new(SystemRandom),
            ),
            watch_sync_queue: WatchSyncQueue {
                sessions: sessions.clone(),
                queue: queue.clone(),
                clock: clock.clone(),
            },
            load_reference_data,
            sign_out_everywhere: SignOutEverywhere {
                sessions: sessions.clone(),
                queue: queue.clone(),
            },
            sessions,
            queue,
            queue_hub,
        })
    }
}

#[cfg(test)]
#[cfg(debug_assertions)]
mod server_tests;
