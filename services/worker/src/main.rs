use std::env;

#[tokio::main]
async fn main() {
    let app_name = env::var("APP_NAME").unwrap_or_else(|_| "Cashout".to_owned());
    let interval = env::var("CALIBRATION_INTERVAL_SECONDS").unwrap_or_else(|_| "86400".to_owned());
    println!("{app_name} calibration worker configured for {interval}s intervals");
}
