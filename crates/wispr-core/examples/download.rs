use std::env;
use std::time::Instant;
use wispr_core::download::download_model;
use wispr_core::manifest::ModelManifest;

fn run() -> wispr_core::Result<()> {
    let mut args = env::args().skip(1);
    let model_id = args.next().ok_or_else(|| {
        wispr_core::CoreError::InvalidManifest("usage: download <model-id> <dir>".into())
    })?;
    let models_dir = args.next().ok_or_else(|| {
        wispr_core::CoreError::InvalidManifest("usage: download <model-id> <dir>".into())
    })?;
    if args.next().is_some() {
        return Err(wispr_core::CoreError::InvalidManifest(
            "usage: download <model-id> <dir>".into(),
        ));
    }
    let manifest = ModelManifest::bundled()?;
    let entry = manifest
        .models()
        .iter()
        .find(|entry| entry.id().as_str() == model_id)
        .ok_or_else(|| {
            wispr_core::CoreError::InvalidManifest(format!("unknown model id: {model_id}"))
        })?;
    let total = entry
        .files()
        .iter()
        .map(|file| file.size_bytes())
        .sum::<u64>();
    let started = Instant::now();
    download_model(
        entry,
        models_dir.as_ref(),
        &mut |done, expected| println!("{done}/{expected} bytes ({total} total)"),
        &|| false,
    )?;
    println!("downloaded {} in {:.2?}", entry.id(), started.elapsed());
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
