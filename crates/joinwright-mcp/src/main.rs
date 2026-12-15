//! The joinwright-mcp program: the bridge that lets MCP clients which start servers as
//! programs over stdio reach the Joinwright server running inside FreeCAD. Stdout
//! carries JSON-RPC, so everything else goes to stderr.

use joinwright_mcp::Settings;
use joinwright_mcp::bridge::{Bridge, DEFAULT_URL};
use rmcp::ServiceExt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: joinwright-mcp [--url URL]

Connects an MCP client that speaks stdio to Joinwright in FreeCAD. FreeCAD serves
agents itself once the Joinwright add-on is installed; this program passes the
client's requests on to it. Start FreeCAD whenever you like: until it is running,
the tools are listed and each call says to start it.

  --url URL   Where FreeCAD serves agents. The default is
              http://127.0.0.1:47652/mcp; FreeCAD uses another port when it was
              started with JOINWRIGHT_PORT set. The host must be 127.0.0.1, [::1]
              or localhost, because the server has no authentication.
  -h, --help  Print this help.

Clients that speak HTTP can connect to FreeCAD directly instead, for example:
  claude mcp add --transport http joinwright http://127.0.0.1:47652/mcp";

/// What the command line asked for.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    /// Where FreeCAD serves agents.
    url: String,
    /// Print the usage and exit.
    help: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            url: DEFAULT_URL.to_string(),
            help: false,
        }
    }
}

/// Reads the arguments after the program name.
fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut given_url = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => options.help = true,
            "--url" => {
                if given_url {
                    return Err("--url can be given only once".to_string());
                }
                let url = args
                    .next()
                    .filter(|url| !url.starts_with('-'))
                    .ok_or("--url needs a URL, such as http://127.0.0.1:47652/mcp")?;
                options.url = local_url(url)?;
                given_url = true;
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(options)
}

/// An `http://` URL on 127.0.0.1, [::1] or localhost with a port, such as
/// http://127.0.0.1:47652/mcp. Requests carry no authentication, so they must never
/// go to another machine.
fn local_url(url: &str) -> Result<String, String> {
    let wrong = || {
        format!(
            "--url {url}: expected an http URL on the loopback address with a port and a path, such as http://127.0.0.1:47652/mcp"
        )
    };
    let rest = url.strip_prefix("http://").ok_or_else(wrong)?;
    let (authority, path) = rest.split_at(rest.find('/').ok_or_else(wrong)?);
    if path.len() < 2 {
        return Err(wrong());
    }
    loopback(authority).map_err(|why| format!("--url {url}: {why}"))?;
    Ok(url.to_string())
}

/// 127.0.0.1, ::1 or localhost, with a port. Other loopback addresses such as
/// 127.0.0.2 or ::ffff:127.0.0.1 are refused too: they are not among the `Host`
/// names FreeCAD's server accepts, so every request to them would get 403.
fn loopback(text: &str) -> Result<SocketAddr, String> {
    let localhost = text
        .split_once(':')
        .filter(|(host, _)| host.eq_ignore_ascii_case("localhost"));
    let address = match localhost {
        Some((_, port)) => port
            .parse::<u16>()
            .ok()
            .map(|port| SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port)),
        None => text.parse::<SocketAddr>().ok(),
    }
    .ok_or_else(|| {
        "expected the loopback address 127.0.0.1, [::1] or localhost with a port, such as 127.0.0.1:47652".to_string()
    })?;
    let allowed = match address.ip() {
        IpAddr::V4(ip) => ip == Ipv4Addr::LOCALHOST,
        IpAddr::V6(ip) => ip == Ipv6Addr::LOCALHOST,
    };
    if !allowed {
        return Err(
            "only the loopback address 127.0.0.1, [::1] or localhost is allowed, because the server has no authentication"
                .to_string(),
        );
    }
    Ok(address)
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse_args(&args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("joinwright-mcp: {error}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if options.help {
        eprintln!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match bridge(&options.url).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("joinwright-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Serves the bridge over stdio until the client closes it.
async fn bridge(url: &str) -> Result<(), String> {
    let running = Bridge::new(url, Settings::from_env())
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|error| format!("couldn't start over stdio: {error}"))?;
    running
        .waiting()
        .await
        .map_err(|error| format!("the stdio session failed: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        parse_args(&args)
    }

    #[test]
    fn with_no_arguments_it_bridges_to_freecads_default_address() {
        assert_eq!(parse(&[]).unwrap(), Options::default());
        assert_eq!(parse(&[]).unwrap().url, "http://127.0.0.1:47652/mcp");
    }

    #[test]
    fn the_url_can_be_another_local_address() {
        for url in [
            "http://127.0.0.1:9000/mcp",
            "http://[::1]:9000/mcp",
            "http://localhost:9000/mcp",
            "http://LOCALHOST:80/other",
        ] {
            assert_eq!(parse(&["--url", url]).unwrap().url, url);
        }
        assert!(
            parse(&[
                "--url",
                "http://127.0.0.1:1/a",
                "--url",
                "http://127.0.0.1:2/b"
            ])
            .unwrap_err()
            .contains("once")
        );
        assert!(parse(&["--url"]).unwrap_err().contains("needs a URL"));
    }

    #[test]
    fn the_url_must_stay_on_this_machine() {
        for url in [
            "http://0.0.0.0:9000/mcp",
            "http://192.168.1.5:9000/mcp",
            "http://example.com:80/mcp",
            "http://127.0.0.2:9000/mcp",
            "http://[::ffff:127.0.0.1]:9000/mcp",
            "http://localhost/mcp",
            "http://127.0.0.1:47652",
            "http://127.0.0.1:47652/",
            "https://127.0.0.1:47652/mcp",
            "127.0.0.1:47652/mcp",
            "nonsense",
        ] {
            let error = parse(&["--url", url]).unwrap_err();
            assert!(error.contains(url), "{error}");
        }
        assert!(
            parse(&["--url", "http://0.0.0.0:9000/mcp"])
                .unwrap_err()
                .contains("loopback")
        );
    }

    #[test]
    fn the_old_modes_are_gone() {
        // The server runs inside FreeCAD now, and the design lives in its documents.
        for gone in ["--http", "--project"] {
            assert!(parse(&[gone]).unwrap_err().contains(gone));
        }
    }

    #[test]
    fn unknown_arguments_are_refused() {
        assert!(parse(&["--colour"]).unwrap_err().contains("--colour"));
        assert!(parse(&["stray"]).unwrap_err().contains("stray"));
    }

    #[test]
    fn help_is_an_option() {
        assert!(parse(&["--help"]).unwrap().help);
        assert!(parse(&["-h"]).unwrap().help);
    }
}
