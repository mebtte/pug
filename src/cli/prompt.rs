use std::io::{self, IsTerminal, Write};

use crate::auth::{Accounts, generate};
use anyhow::{Result, ensure};

pub fn line(message: &str) -> Result<String> {
    print!("{message}");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(input.trim().to_owned())
}

pub async fn reset_username(db: &Accounts) -> Result<()> {
    let username = line("New username: ")?;
    db.reset(Some(&username), None).await?;
    println!("Username updated. All sessions have been revoked.");
    Ok(())
}

pub async fn reset_password(db: &Accounts) -> Result<()> {
    ensure!(
        io::stdout().is_terminal(),
        "Run password reset from an interactive terminal"
    );
    let password = rpassword::prompt_password("New password (leave empty to generate): ")?;
    if password.is_empty() {
        let new = generate(20);
        db.reset(None, Some(new.clone())).await?;
        println!("Generated password: {new}");
    } else {
        ensure!(
            password == rpassword::prompt_password("Confirm password: ")?,
            "Passwords do not match"
        );
        db.reset(None, Some(password)).await?;
    }
    println!("Password updated. All sessions have been revoked.");
    Ok(())
}
