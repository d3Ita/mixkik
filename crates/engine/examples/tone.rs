//! Joue un son test (440 Hz, -12 dBFS) vers une sortie, pour vérifier un routage.
//!
//! ```text
//! cargo run -p mixkik-engine --example tone -- "CABLE Input" 10
//! ```
//!
//! Premier argument : morceau du nom de la sortie (vide = sortie par défaut).
//! Second argument : durée en secondes (5 par défaut).

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

    let mut args = std::env::args().skip(1);
    let pattern = args.next().unwrap_or_default().to_lowercase();
    let seconds: f64 = args.next().map_or(Ok(5.0), |s| s.parse())?;

    let _ = wasapi::initialize_mta();
    let enumerator = DeviceEnumerator::new()?;
    let device = if pattern.is_empty() {
        enumerator.get_default_device(Direction::Render)?
    } else {
        let mut found = None;
        for d in &enumerator.get_device_collection(Direction::Render)? {
            let d = d?;
            if d.get_friendlyname()?.to_lowercase().contains(&pattern) {
                found = Some(d);
                break;
            }
        }
        found.ok_or("sortie introuvable")?
    };
    println!(
        "Son test vers « {} » pendant {seconds} s",
        device.get_friendlyname()?
    );

    let mut client = device.get_iaudioclient()?;
    let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
    let (period, _) = client.get_device_period()?;
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: period,
    };
    client.initialize_client(&format, Direction::Render, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let render = client.get_audiorenderclient()?;
    let mut buffer = vec![0.0f32; client.get_buffer_size()? as usize * 2];

    let amplitude = 10f32.powf(-12.0 / 20.0);
    let step = std::f32::consts::TAU * 440.0 / 48_000.0;
    let mut phase = 0.0f32;
    let total = (seconds * 48_000.0) as usize;
    let mut written = 0usize;
    client.start_stream()?;
    while written < total {
        event.wait_for_event(1_000)?;
        let frames = client.get_available_space_in_frames()? as usize;
        let block = &mut buffer[..frames * 2];
        for frame in block.as_chunks_mut::<2>().0 {
            let s = amplitude * phase.sin();
            phase = (phase + step) % std::f32::consts::TAU;
            frame.fill(s);
        }
        render.write_to_device(bytemuck::cast_slice(block), None)?;
        written += frames;
    }
    client.stop_stream()?;
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
