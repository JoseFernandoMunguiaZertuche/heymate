use heymate_core::Conversation;
use std::io::Write;

// One request per process: native clients can cancel by closing the worker.
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let stream = std::env::args().nth(1).as_deref() == Some("--stream");
    let result = match serde_json::from_reader::<_, Conversation>(std::io::stdin().lock()) {
        Ok(chat) if stream => {
            chat.stream(|delta| {
                println!("{}", serde_json::json!({"delta":delta}));
                let _ = std::io::stdout().flush();
            })
            .await
        }
        Ok(chat) => chat.reply().await,
        Err(_) => Err("Invalid conversation request.".into()),
    };
    if stream {
        let event = match result {
            Ok(reply) => serde_json::json!({"reply":reply}),
            Err(error) => serde_json::json!({"error":error}),
        };
        println!("{event}");
        return;
    }
    match result {
        Ok(reply) => println!("{reply}"),
        Err(message) => {
            println!("{message}");
            std::process::exit(1);
        }
    }
}
