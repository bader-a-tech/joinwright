//! The joinwright-mcp binary: the Joinwright MCP server over stdio or local HTTP.
//! Stdout carries JSON-RPC over stdio, so everything else goes to stderr.

use joinwright_core::catalog::Catalog;
use joinwright_mcp::JoinwrightServer;
use rmcp::ServiceExt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
Usage: joinwright-mcp [--project PATH] [--http [ADDRESS]]

  --project PATH    Load the design from PATH if it exists, and save it there after
                    every kept change. Run only one server on a project file
                    at a time; two would overwrite each other's designs.
  --http [ADDRESS]  Serve Streamable HTTP at http://ADDRESS/mcp instead of stdio.
                    ADDRESS must be 127.0.0.1, [::1] or localhost with a port,
                    such as 127.0.0.1:8765 (the default), [::1]:8765 or
                    localhost:8765, because the server has no authentication.
                    Port 0 picks a free port and prints it.
  -h, --help        Print this help.";

/// The default HTTP address.
const DEFAULT_HTTP: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 8765);

/// What the command line asked for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    /// The project file to load and save, if any.
    project: Option<PathBuf>,
    /// Serve HTTP on this address instead of stdio.
    http: Option<SocketAddr>,
    /// Print the usage and exit.
    help: bool,
}

/// Reads the arguments after the program name.
fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.iter().peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => options.help = true,
            "--project" => {
                if options.project.is_some() {
                    return Err("--project can be given only once".to_string());
                }
                // A flag where the path should be means the path was left out; taking
                // it as a file name would hide the mistake and swallow the flag.
                let path = args
                    .next_if(|next| !next.starts_with('-'))
                    .ok_or("--project needs a path")?;
                options.project = Some(PathBuf::from(path));
            }
            "--http" => {
                if options.http.is_some() {
                    return Err("--http can be given only once".to_string());
                }
                let address = match args.next_if(|next| !next.starts_with('-')) {
                    Some(address) => loopback(address)?,
                    None => DEFAULT_HTTP,
                };
                options.http = Some(address);
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(options)
}

/// 127.0.0.1, ::1 or localhost, with a port. The server has no authentication, so it
/// must never listen where another machine can reach it. Other loopback addresses
/// such as 127.0.0.2 or ::ffff:127.0.0.1 are refused too: they are not among the
/// `Host` names the server accepts, so every request to them would get 403.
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
        format!(
            "--http {text}: expected a loopback address with a port, such as 127.0.0.1:8765, [::1]:8765 or localhost:8765"
        )
    })?;
    let allowed = match address.ip() {
        IpAddr::V4(ip) => ip == Ipv4Addr::LOCALHOST,
        IpAddr::V6(ip) => ip == Ipv6Addr::LOCALHOST,
    };
    if !allowed {
        return Err(format!(
            "--http {text}: only the loopback address 127.0.0.1, [::1] or localhost is allowed, because the server has no authentication"
        ));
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
    let server = match &options.project {
        Some(path) => match JoinwrightServer::with_project_file(Catalog::builtin(), path) {
            Ok(server) => server,
            Err(error) => {
                eprintln!("joinwright-mcp: {error}");
                return ExitCode::FAILURE;
            }
        },
        None => JoinwrightServer::new(Catalog::builtin()),
    };
    let outcome = match options.http {
        Some(address) => serve_http(server, address).await,
        None => serve_stdio(server).await,
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("joinwright-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn serve_stdio(server: JoinwrightServer) -> Result<(), String> {
    let running = server
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|error| format!("couldn't start over stdio: {error}"))?;
    running
        .waiting()
        .await
        .map_err(|error| format!("the stdio session failed: {error}"))?;
    Ok(())
}

/// Serves Streamable HTTP at `/mcp` until Ctrl+C. See [`joinwright_mcp::http::serve`]
/// for what is allowed in.
async fn serve_http(server: JoinwrightServer, address: SocketAddr) -> Result<(), String> {
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|error| format!("couldn't listen on {address}: {error}"))?;
    // The bound address, so port 0 shows the port the system picked.
    let bound = listener
        .local_addr()
        .map_err(|error| format!("couldn't read the listening address: {error}"))?;
    eprintln!("Joinwright MCP server listening on http://{bound}/mcp");
    let shutdown = tokio_util::sync::CancellationToken::new();
    let on_ctrl_c = shutdown.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        on_ctrl_c.cancel();
    });
    joinwright_mcp::http::serve(server, listener, shutdown).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    use std::path::PathBuf;

    fn parse(args: &[&str]) -> Result<Options, String> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        parse_args(&args)
    }

    fn http(address: &str) -> Option<SocketAddr> {
        Some(address.parse().unwrap())
    }

    #[test]
    fn with_no_arguments_it_serves_stdio_without_a_file() {
        assert_eq!(parse(&[]).unwrap(), Options::default());
        assert_eq!(parse(&[]).unwrap().http, None);
    }

    #[test]
    fn http_defaults_to_the_local_port() {
        assert_eq!(parse(&["--http"]).unwrap().http, http("127.0.0.1:8765"));
        let both = parse(&["--http", "--project", "p.json"]).unwrap();
        assert_eq!(both.http, http("127.0.0.1:8765"));
        assert_eq!(both.project, Some(PathBuf::from("p.json")));
    }

    #[test]
    fn http_takes_a_loopback_address() {
        assert_eq!(
            parse(&["--http", "127.0.0.1:9000"]).unwrap().http,
            http("127.0.0.1:9000")
        );
        assert_eq!(
            parse(&["--http", "[::1]:9000"]).unwrap().http,
            http("[::1]:9000")
        );
        assert_eq!(
            parse(&["--http", "localhost:9000"]).unwrap().http,
            http("127.0.0.1:9000")
        );
        assert_eq!(
            parse(&["--http", "LOCALHOST:80"]).unwrap().http,
            http("127.0.0.1:80")
        );
    }

    #[test]
    fn http_refuses_any_other_address() {
        for address in [
            "0.0.0.0:9000",
            "192.168.1.5:9000",
            "example.com:80",
            "nonsense",
            "127.0.0.2:9000",
            "[::ffff:127.0.0.1]:9000",
            "localhost",
            "localhost:port",
            "127.0.0.1",
        ] {
            let error = parse(&["--http", address]).unwrap_err();
            assert!(error.contains(address), "{error}");
        }
        assert!(
            parse(&["--http", "0.0.0.0:9000"])
                .unwrap_err()
                .contains("loopback")
        );
    }

    #[test]
    fn project_takes_a_path() {
        let options = parse(&["--project", "p.json"]).unwrap();
        assert_eq!(options.project, Some(PathBuf::from("p.json")));
        assert!(parse(&["--project"]).unwrap_err().contains("--project"));
        // A flag where the path should be is a forgotten path, not a file name.
        let error = parse(&["--project", "--http"]).unwrap_err();
        assert!(error.contains("--project needs a path"), "{error}");
        assert!(parse(&["--project", "-h"]).is_err());
    }

    #[test]
    fn unknown_arguments_are_refused() {
        assert!(parse(&["--colour"]).unwrap_err().contains("--colour"));
        assert!(parse(&["stray"]).unwrap_err().contains("stray"));
        assert!(
            parse(&["--project", "a", "--project", "b"])
                .unwrap_err()
                .contains("once")
        );
    }

    #[test]
    fn help_is_an_option() {
        assert!(parse(&["--help"]).unwrap().help);
        assert!(parse(&["-h"]).unwrap().help);
    }
}
