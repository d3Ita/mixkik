//! Règle le volume d'une appli dans Windows, comme le ferait mixkik.
//!
//! ```text
//! cargo run -p mixkik-engine --example app_volume -- Spotify.exe 0.5
//! cargo run -p mixkik-engine --example app_volume -- Spotify.exe      (lecture)
//! ```

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use mixkik_engine::process::{find_app_root, list_processes, process_tree};
    let mut args = std::env::args().skip(1);
    let exe = args.next().ok_or("nom d'exécutable attendu")?;
    let processes = list_processes();
    let root = find_app_root(&processes, std::slice::from_ref(&exe)).ok_or("appli non lancée")?;
    let tree = process_tree(&processes, root.pid);
    let Some(volume) = args.next() else {
        println!("{exe} : {:?}", mixkik_engine::sessions::volumes(&tree)?);
        return Ok(());
    };
    let volume: f32 = volume.parse()?;
    let n = mixkik_engine::sessions::apply(&tree, volume, false)?;
    println!("{exe} : volume {volume} appliqué à {n} session(s)");
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
