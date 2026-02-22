use colored::Colorize;

const PREFIX: &str = "[MultiServer]";

pub fn info(message: &str) {
    println!("{} {}", PREFIX.cyan().bold(), message);
}

pub fn connected(session_id: &str) {
    println!(
        "{} {} session: {}",
        PREFIX.cyan().bold(),
        "✓ Connected to daemon —".green().bold(),
        session_id.dimmed(),
    );
}

pub fn connect_error(error: &str) {
    println!(
        "{} {} {}",
        PREFIX.cyan().bold(),
        "✗ Connection error:".red().bold(),
        error,
    );
}

pub fn disconnected() {
    println!(
        "{} {}",
        PREFIX.cyan().bold(),
        "Disconnected from daemon".yellow(),
    );
}

pub fn error(context: &str, message: &str) {
    println!(
        "{} {} [{}]: {}",
        PREFIX.cyan().bold(),
        "ERROR".red().bold(),
        context.yellow(),
        message,
    );
}

pub fn server_list_received(count: usize) {
    println!(
        "{} Server list updated ({} server{}).",
        PREFIX.cyan().bold(),
        count,
        if count == 1 { "" } else { "s" },
    );
}
