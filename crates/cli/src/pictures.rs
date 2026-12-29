use prince_inventory_client::InventoryClient;
use prince_inventory_core::{Picture, PictureId};

use crate::context::Context;
use crate::error::CliError;
use crate::output::escape_line;

/// Prints the names that have every one of `words` in their name or their words.
pub async fn run(context: &Context, words: &[String]) -> Result<(), CliError> {
    let mut pictures = context.client.pictures().await?;
    pictures.retain(|picture| matches(picture, words));
    let lines: Vec<String> = pictures.iter().map(line).collect();
    context.answer(&pictures, &lines.join("\n"))
}

/// The id, if the server's library has a name with it.
///
/// Fails with `validation` for a text that is no id, and with `unknown_picture` for one the
/// library does not have.
pub async fn find_picture(client: &InventoryClient, id: &str) -> Result<PictureId, CliError> {
    let id = PictureId::parse(id)?;
    let library = client.pictures().await?;
    if !library.iter().any(|picture| picture.id == id) {
        return Err(CliError::unknown_picture(id.as_str()));
    }
    Ok(id)
}

fn matches(picture: &Picture, words: &[String]) -> bool {
    let name = picture.name.to_lowercase();
    words.iter().all(|word| {
        let word = word.to_lowercase();
        name.contains(&word) || picture.words.iter().any(|known| known.contains(&word))
    })
}

fn line(picture: &Picture) -> String {
    format!(
        "{}  {} ({})",
        escape_line(picture.id.as_str()),
        escape_line(&picture.name),
        escape_line(&picture.category)
    )
}
