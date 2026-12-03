use tapmypc_core::{activity::ActivityFeed, audio::AudioNotice};
pub enum WakeError {
    Invalid(String),
    Unavailable(&'static str),
    Failed,
}
pub async fn send(
    endpoint: &crate::network::Endpoint,
    activity: &ActivityFeed,
    mac: &str,
) -> Result<AudioNotice, WakeError> {
    let packet = tapmypc_core::networking::magic_packet(mac)
        .map_err(|message| WakeError::Invalid(message.to_owned()))?;
    if matches!(endpoint.route, crate::network::Route::Bluetooth) {
        return Err(WakeError::Unavailable(
            "Wake relay requires a network listener.",
        ));
    }
    let (source, info) = endpoint
        .network
        .wake_source()
        .await
        .ok_or(WakeError::Unavailable(
            "No active local adapter for wake relay.",
        ))?;
    activity.publish(crate::controls::notice(
        "Wake PC",
        "Sending one wake packet…".into(),
        "Running",
    ));
    let result = async {
        let socket = tokio::net::UdpSocket::bind((source.ip(), 0)).await?;
        socket.set_broadcast(true)?;
        socket
            .send_to(&packet, (info.destination, info.port))
            .await?;
        std::io::Result::Ok(())
    }
    .await;
    match result {
        Ok(()) => Ok(activity.publish(crate::controls::notice(
            "Wake PC",
            "Wake packet submitted. Check the target PC for confirmation.".into(),
            "Requested",
        ))),
        Err(_) => {
            activity.publish(crate::controls::notice(
                "Wake PC",
                "Wake packet could not be sent.".into(),
                "Failed",
            ));
            Err(WakeError::Failed)
        }
    }
}
