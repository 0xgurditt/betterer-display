//! Command line interface: `bettererdisplay <command> ...`.

use anyhow::{Context, Result, anyhow, bail};

use crate::cg::{self, DisplayId};
use crate::ddc::{self, vcp};
use crate::edid::Edid;
use crate::ffi;
use crate::virtual_display;

const HELP: &str = "\
BettererDisplay — display control from the terminal

USAGE: bettererdisplay <command> [args]

  list                                List displays
  get <display> <property>            brightness | contrast | volume | input
  set <display> <property> <value>    brightness/contrast/volume 0-100, input (hex or name)
  modes <display>                     List display modes
  mode <display> <W>x<H>[@Hz] [hidpi] Switch display mode
  main <display>                      Make display the main display
  ddc <display> read <code>           Raw DDC read (hex VCP code)
  ddc <display> write <code> <value>  Raw DDC write
  edid <display>                      Show EDID info
  virtual <W>x<H> [hidpi] [secs]      Create a temporary virtual screen and list its modes

<display> is an index from `list`, a display id, `main`, `builtin`,
`external`, or part of the display name.
(With no arguments the menu bar app starts.)
";

struct Target {
    id: DisplayId,
    name: String,
    ddc: Option<u64>,
}

fn display_name(id: DisplayId) -> String {
    ffi::display_name(id).unwrap_or_else(|| format!("Display {id}"))
}

fn ddc_handle_for(facts: &cg::DisplayFacts, services: &[ffi::AvService], externals: usize) -> Option<u64> {
    if facts.builtin {
        return None;
    }
    services
        .iter()
        .find(|s| s.vendor == facts.vendor && s.product == facts.model && s.serial == facts.serial)
        .or_else(|| services.iter().find(|s| s.vendor == facts.vendor && s.product == facts.model))
        .or_else(|| (services.len() == 1 && externals == 1).then(|| &services[0]))
        .map(|s| s.handle)
}

fn targets() -> Vec<Target> {
    let services = ffi::av_services();
    let ids = cg::online_displays();
    let facts: Vec<_> = ids.iter().map(|id| cg::facts(*id)).collect();
    let externals = facts.iter().filter(|f| !f.builtin && f.vendor != virtual_display::VENDOR).count();
    facts
        .iter()
        .map(|f| Target {
            id: f.id,
            name: display_name(f.id),
            ddc: ddc_handle_for(f, &services, externals),
        })
        .collect()
}

fn select(selector: &str) -> Result<Target> {
    let all = targets();
    let lower = selector.to_lowercase();
    let pick = |pred: &dyn Fn(&Target) -> bool| all.iter().position(|t| pred(t));
    let index = match lower.as_str() {
        "main" => pick(&|t| t.id == cg::main_display()),
        "builtin" | "internal" => pick(&|t| cg::facts(t.id).builtin),
        "external" => pick(&|t| !cg::facts(t.id).builtin),
        _ => match lower.parse::<u32>() {
            Ok(n) if (n as usize) < all.len() => Some(n as usize),
            Ok(n) => pick(&|t| t.id == n),
            Err(_) => pick(&|t| t.name.to_lowercase().contains(&lower)),
        },
    };
    index
        .map(|i| all.into_iter().nth(i).unwrap())
        .ok_or_else(|| anyhow!("no display matches '{selector}' (see `bettererdisplay list`)"))
}

fn parse_code(s: &str) -> Result<u8> {
    let s = s.trim_start_matches("0x").trim_start_matches("0X");
    u8::from_str_radix(s, 16).with_context(|| format!("bad VCP code '{s}'"))
}

fn property_code(property: &str) -> Result<u8> {
    Ok(match property {
        "brightness" => vcp::BRIGHTNESS,
        "contrast" => vcp::CONTRAST,
        "volume" => vcp::VOLUME,
        "input" => vcp::INPUT_SOURCE,
        _ => bail!("unknown property '{property}'"),
    })
}

fn require_ddc(t: &Target) -> Result<u64> {
    t.ddc.ok_or_else(|| anyhow!("{} does not have a DDC connection", t.name))
}

fn print_read(result: ddc::ReadResult) {
    match result {
        ddc::ReadResult::Value(cur, max) => println!("{cur} (max {max})"),
        ddc::ReadResult::Unsupported => println!("unsupported by this monitor"),
        ddc::ReadResult::Failed => println!("no response"),
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let arg = |i: usize| args.get(i).map(String::as_str).ok_or_else(|| anyhow!("missing argument\n\n{HELP}"));
    match args.first().map(String::as_str) {
        None | Some("help" | "-h" | "--help") => print!("{HELP}"),
        Some("list") => {
            for (i, t) in targets().iter().enumerate() {
                let f = cg::facts(t.id);
                let mode = cg::current_mode(t.id).map(|m| m.describe()).unwrap_or_default();
                let mut tags = Vec::new();
                if f.main {
                    tags.push("main".to_string());
                }
                if f.builtin {
                    tags.push("built-in".to_string());
                }
                if f.vendor == virtual_display::VENDOR {
                    tags.push("virtual".to_string());
                }
                if let Some(m) = f.mirror_of {
                    tags.push(format!("mirrors {m}"));
                }
                if t.ddc.is_some() {
                    tags.push("ddc".to_string());
                }
                if ffi::native_brightness_supported(t.id) {
                    tags.push("native-brightness".to_string());
                }
                println!("[{i}] {} (id {}) — {mode} [{}]", t.name, t.id, tags.join(", "));
            }
        }
        Some("get") => {
            let t = select(arg(1)?)?;
            let property = arg(2)?;
            if property == "brightness" && ffi::native_brightness_supported(t.id) {
                let v = ffi::native_brightness(t.id).unwrap_or(0.0);
                println!("{}", (v * 100.0).round());
                return Ok(());
            }
            let result = ddc::read(require_ddc(&t)?, property_code(property)?);
            if property == "input" {
                if let ddc::ReadResult::Value(cur, _) = result {
                    println!("{} (0x{:02X})", ddc::input_name(cur), cur);
                    return Ok(());
                }
            }
            print_read(result);
        }
        Some("set") => {
            let t = select(arg(1)?)?;
            let property = arg(2)?;
            let value = arg(3)?;
            if property == "input" {
                let code = ddc::INPUT_SOURCES
                    .iter()
                    .find(|(_, n)| n.to_lowercase().replace(' ', "") == value.to_lowercase().replace(' ', ""))
                    .map(|(c, _)| *c)
                    .map_or_else(|| parse_code(value).map(u16::from), Ok)?;
                let ok = ddc::write(require_ddc(&t)?, vcp::INPUT_SOURCE, code);
                println!("{}", if ok { "ok" } else { "failed" });
                return Ok(());
            }
            let percent: f32 = value.parse().context("value must be 0-100")?;
            let fraction = (percent / 100.0).clamp(0.0, 1.0);
            if property == "brightness" && ffi::native_brightness_supported(t.id) {
                ffi::set_native_brightness(t.id, fraction);
                println!("ok");
                return Ok(());
            }
            let handle = require_ddc(&t)?;
            let code = property_code(property)?;
            let max = match ddc::read(handle, code) {
                ddc::ReadResult::Value(_, max) if max > 0 => max,
                ddc::ReadResult::Unsupported => bail!("{property} is not supported by {}", t.name),
                _ => 100,
            };
            let ok = ddc::write(handle, code, (fraction * max as f32).round() as u16);
            println!("{}", if ok { "ok" } else { "failed" });
        }
        Some("modes") => {
            let t = select(arg(1)?)?;
            let current = cg::current_mode(t.id);
            for m in cg::all_modes(t.id) {
                let mark = if current.as_ref().is_some_and(|c| c.same_mode(&m)) { "*" } else { " " };
                let native = if m.native { " (native)" } else { "" };
                println!("{mark} {}  [{}×{} px]{native}", m.describe(), m.pixel_width, m.pixel_height);
            }
        }
        Some("mode") => {
            let t = select(arg(1)?)?;
            let spec = arg(2)?;
            let want_hidpi = args.iter().skip(3).any(|a| a == "hidpi");
            let (res, hz) = match spec.split_once('@') {
                Some((r, hz)) => (r, Some(hz.parse::<u32>().context("bad refresh rate")?)),
                None => (spec, None),
            };
            let (w, h) = res.split_once('x').ok_or_else(|| anyhow!("use WxH"))?;
            let (w, h): (u32, u32) = (w.parse()?, h.parse()?);
            let current_hz = cg::current_mode(t.id).map(|m| m.refresh_hz());
            let mode = cg::all_modes(t.id)
                .into_iter()
                .filter(|m| m.width == w && m.height == h && m.hidpi() == want_hidpi)
                .filter(|m| hz.is_none_or(|hz| m.refresh_hz() == hz))
                .max_by_key(|m| (Some(m.refresh_hz()) == current_hz, m.refresh_hz()))
                .ok_or_else(|| anyhow!("no matching mode (see `bettererdisplay modes`)"))?;
            cg::set_mode(t.id, &mode)?;
            println!("switched {} to {}", t.name, mode.describe());
        }
        Some("main") => {
            let t = select(arg(1)?)?;
            cg::set_main(t.id)?;
            println!("{} is now the main display", t.name);
        }
        Some("ddc") => {
            let t = select(arg(1)?)?;
            let handle = require_ddc(&t)?;
            match arg(2)? {
                "read" => print_read(ddc::read(handle, parse_code(arg(3)?)?)),
                "write" => {
                    let ok = ddc::write(handle, parse_code(arg(3)?)?, arg(4)?.parse()?);
                    println!("{}", if ok { "ok" } else { "failed" });
                }
                other => bail!("unknown ddc action '{other}'"),
            }
        }
        Some("edid") => {
            let t = select(arg(1)?)?;
            let data = ffi::av_edid(require_ddc(&t)?).ok_or_else(|| anyhow!("no EDID available"))?;
            match Edid::parse(&data) {
                Some(e) => {
                    println!("Name:          {}", e.name.unwrap_or_default());
                    println!("Manufacturer:  {} (product 0x{:04X})", e.manufacturer, e.product_code);
                    println!("Serial:        {}", e.serial_text.unwrap_or_else(|| e.serial.to_string()));
                    println!("Manufactured:  week {} of {}", e.week, e.year);
                    println!("EDID version:  {}", e.version);
                    println!("Size:          {} × {} cm", e.size_cm.0, e.size_cm.1);
                    if let Some((w, h)) = e.preferred {
                        println!("Preferred:     {w} × {h}");
                    }
                    println!("Raw length:    {} bytes", data.len());
                }
                None => println!("EDID could not be parsed ({} bytes)", data.len()),
            }
        }
        Some("virtual") => {
            let (w, h) = arg(1)?.split_once('x').ok_or_else(|| anyhow!("use WxH"))?;
            let (w, h): (u32, u32) = (w.parse()?, h.parse()?);
            let hidpi = args.iter().any(|a| a == "hidpi");
            let secs: u64 = args.iter().skip(2).find_map(|a| a.parse().ok()).unwrap_or(3);
            let screen = virtual_display::create(
                "BettererDisplay Test",
                w,
                h,
                hidpi,
                60.0,
                virtual_display::PRODUCT_STANDALONE,
                0xFFFF,
                virtual_display::size_mm(w, h),
            )
            .ok_or_else(|| anyhow!("could not create virtual display"))?;
            println!("created virtual display id {}", screen.display_id);
            // Let the window server register the new display.
            run_loop_for(1.5);
            let current = cg::current_mode(screen.display_id);
            for m in cg::all_modes(screen.display_id) {
                let mark = if current.as_ref().is_some_and(|c| c.same_mode(&m)) { "*" } else { " " };
                println!("{mark} {}  [{}×{} px]", m.describe(), m.pixel_width, m.pixel_height);
            }
            run_loop_for(secs as f64);
            drop(screen);
            println!("removed");
        }
        Some(other) => bail!("unknown command '{other}'\n\n{HELP}"),
    }
    Ok(())
}

fn run_loop_for(seconds: f64) {
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRunLoopRunInMode(mode: *const std::ffi::c_void, seconds: f64, return_after: u8) -> i32;
        static kCFRunLoopDefaultMode: *const std::ffi::c_void;
    }
    unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, seconds, 0) };
}
