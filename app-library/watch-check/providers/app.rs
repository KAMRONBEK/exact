use exact_app::Error;
use exact_packages::{
    auth_session, bluetooth, calls, device, local_auth, local_network, location, media,
    notifications, passkeys, sign_in, vision,
};

#[derive(Default)]
struct Providers;
exact_app::export!(Providers: probeProviders);

impl Providers {
    async fn probe_providers(&self) -> Result<String, Error> {
        self.read()
            .await
            .or_else(|error| Ok(format!("provider error {error:?}")))
    }

    async fn read(&self) -> Result<String, Error> {
        assert_eq!(device::get_info().await?.os, "watchos");
        device::get_network().await?;
        device::network_changes().next().await.unwrap()?;
        location::geolocation_permission().await?;
        local_auth::can_authenticate().await?;
        notifications::unsubscribe_push().await?;
        passkeys::get_client_capabilities(Default::default()).await?;
        assert!(!passkeys::is_supported().await?);
        let state = bluetooth::state().next().await.unwrap()?;
        assert!(!state.status.is_empty());
        let level = media::audio_level().next().await.unwrap()?;
        assert_eq!(level, 0.0);
        let mut nearby = local_network::nearby_services(local_network::NearbyServicesOptions {
            r#type: "_speaker._tcp".into(),
        });
        nearby.next().await.unwrap()?;
        let picture = std::env::temp_dir().join("picture.png");
        std::fs::write(
            &picture,
            [
                137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0,
                1, 8, 0, 0, 0, 0, 58, 126, 155, 85, 0, 0, 0, 10, 73, 68, 65, 84, 120, 156, 99, 248,
                15, 0, 1, 1, 1, 0, 177, 56, 246, 20, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
            ],
        )
        .unwrap();
        let image = vision::crop_image(vision::CropImageOptions {
            image: "app:/tmp/picture.png".into(),
            crop: vision::VisionBox {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
        })
        .await?;
        let resized = vision::resize_image(vision::ResizeImageOptions {
            image,
            ..Default::default()
        })
        .await?;
        std::fs::remove_file(picture).unwrap();
        assert_eq!((resized.width, resized.height), (1.0, 1.0));
        assert!(resized.size > 0.0);
        let _calls = calls::call_events();
        // Exercise the provider's URL validation without opening a sign-in sheet.
        let invalid = auth_session::open_auth_session(auth_session::OpenAuthSessionOptions {
            callback: "providers:/done".into(),
            state: "nonce".into(),
            url: "file:///invalid".into(),
            ..Default::default()
        })
        .await
        .unwrap_err();
        assert_eq!(invalid.code, "invalidArgument");
        let state = sign_in::get_apple_credential_state(sign_in::GetAppleCredentialStateOptions {
            user_id: "unregistered".into(),
        })
        .await;
        if let Err(error) = state {
            assert_ne!(error.code, "E_UNSUPPORTED");
        }
        Ok("providers ready".into())
    }

    // The simulator can wait indefinitely for notification settings and registration.
    // Compile those calls alongside the ones that need a person or peripheral.
    #[allow(dead_code)]
    async fn device_calls(&self) -> Result<(), Error> {
        location::get_current_position().await?;
        local_auth::authenticate(Default::default()).await?;
        bluetooth::request_bluetooth().await?;
        let _scan = bluetooth::scan(Default::default());
        let _packets = bluetooth::notifications(Default::default());
        bluetooth::write(Default::default()).await?;
        sign_in::sign_in_with_apple(Default::default()).await?;
        sign_in::sign_in_with_google(Default::default()).await?;
        notifications::schedule_local(Default::default()).await?;
        notifications::cancel_local(Default::default()).await?;
        notifications::request_notification_permission().await?;
        notifications::notification_status().await?;
        notifications::notification_settings().await?;
        notifications::subscribe_push().await?;
        notifications::push_subscription().await?;
        media::start_audio_recording().await?;
        media::stop_audio_recording().await?;
        Ok(())
    }
}
