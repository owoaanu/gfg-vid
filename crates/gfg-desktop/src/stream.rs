use std::io::SeekFrom;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static STREAM_PORT: AtomicU16 = AtomicU16::new(0);

pub fn get_stream_port() -> u16 {
    STREAM_PORT.load(Ordering::Relaxed)
}

pub fn url_decode(s: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let h1 = bytes.next().unwrap_or(b'0');
            let h2 = bytes.next().unwrap_or(b'0');
            let hex = [h1, h2];
            if let Ok(num) = u8::from_str_radix(std::str::from_utf8(&hex).unwrap_or("0"), 16) {
                out.push(num);
                continue;
            }
        }
        if b == b'+' {
            out.push(b' ');
        } else {
            out.push(b);
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

pub async fn start_stream_server() -> Result<u16, Box<dyn std::error::Error + Send + Sync>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    STREAM_PORT.store(port, Ordering::Relaxed);
    println!("\x1b[1;32m[STREAM SERVER]\x1b[0m Native media streaming listening on 127.0.0.1:{}", port);

    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, addr)) => {
                    tokio::spawn(async move {
                        if let Err(e) = handle_connection(stream, addr).await {
                            // Client disconnected or closed stream prematurely
                            let _ = e;
                        }
                    });
                }
                Err(e) => {
                    eprintln!("[STREAM SERVER] Accept error: {}", e);
                    break;
                }
            }
        }
    });

    Ok(port)
}

async fn handle_connection(mut stream: TcpStream, _addr: SocketAddr) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }

    let request_str = String::from_utf8_lossy(&buf[..n]);
    let mut lines = request_str.lines();
    let request_line = match lines.next() {
        Some(l) => l,
        None => return Ok(()),
    };

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(());
    }

    let method = parts[0];
    let uri = parts[1];

    // Handle CORS preflight OPTIONS request
    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\n\
                    Access-Control-Allow-Origin: *\r\n\
                    Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
                    Access-Control-Allow-Headers: Range, Accept, Origin, Content-Type, Authorization\r\n\
                    Access-Control-Expose-Headers: Content-Range, Content-Length, Accept-Ranges, Content-Type\r\n\
                    Access-Control-Max-Age: 86400\r\n\
                    Connection: keep-alive\r\n\
                    Content-Length: 0\r\n\r\n";
        stream.write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    // Extract path query parameter
    let raw_path = if let Some(idx) = uri.find("path=") {
        let after = &uri[idx + 5..];
        if let Some(end_idx) = after.find('&') {
            &after[..end_idx]
        } else {
            after
        }
    } else {
        ""
    };

    let decoded_path = url_decode(raw_path);
    let path = resolve_file_path(&decoded_path);

    if !path.exists() {
        eprintln!("\x1b[1;31m[STREAM 404]\x1b[0m File not found on disk: {}", decoded_path);
        let resp = "HTTP/1.1 404 Not Found\r\n\
                    Content-Length: 9\r\n\
                    Access-Control-Allow-Origin: *\r\n\
                    Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
                    Access-Control-Expose-Headers: Content-Range, Content-Length, Accept-Ranges\r\n\r\n\
                    Not Found";
        stream.write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    let meta = tokio::fs::metadata(&path).await?;
    let file_len = meta.len();

    // Check Range header
    let mut range_header = None;
    for line in lines {
        if line.to_ascii_lowercase().starts_with("range:") {
            range_header = Some(line[6..].trim().to_string());
            break;
        }
    }

    let content_type = guess_content_type(&path);

    if let Some(range_val) = range_header {
        // Parse "bytes=start-end"
        if let Some(spec) = range_val.strip_prefix("bytes=") {
            let range_parts: Vec<&str> = spec.split('-').collect();
            let start: u64 = range_parts[0].parse().unwrap_or(0);
            let end: u64 = if range_parts.len() > 1 && !range_parts[1].is_empty() {
                range_parts[1].parse().unwrap_or(file_len - 1)
            } else {
                file_len - 1
            };

            let start = start.min(file_len - 1);
            let end = end.min(file_len - 1);
            let chunk_size = end - start + 1;

            println!(
                "\x1b[1;36m[STREAM 206]\x1b[0m Range bytes {}-{}/{} ({}) -> {}",
                start, end, file_len, path.file_name().and_then(|n| n.to_str()).unwrap_or("media"), content_type
            );

            let header = format!(
                "HTTP/1.1 206 Partial Content\r\n\
                 Content-Type: {}\r\n\
                 Content-Range: bytes {}-{}/{}\r\n\
                 Content-Length: {}\r\n\
                 Accept-Ranges: bytes\r\n\
                 Access-Control-Allow-Origin: *\r\n\
                 Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
                 Access-Control-Allow-Headers: Range, Accept, Origin, Content-Type\r\n\
                 Access-Control-Expose-Headers: Content-Range, Content-Length, Accept-Ranges, Content-Type\r\n\
                 Connection: keep-alive\r\n\r\n",
                content_type, start, end, file_len, chunk_size
            );

            stream.write_all(header.as_bytes()).await?;

            if method != "HEAD" {
                let mut file = File::open(&path).await?;
                file.seek(SeekFrom::Start(start)).await?;
                let mut take = file.take(chunk_size);
                tokio::io::copy(&mut take, &mut stream).await?;
            }

            return Ok(());
        }
    }

    // Default Full 200 response
    println!(
        "\x1b[1;32m[STREAM 200]\x1b[0m Full response ({} MB) -> {}",
        file_len / (1024 * 1024),
        path.file_name().and_then(|n| n.to_str()).unwrap_or("media")
    );

    let header = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Accept-Ranges: bytes\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
         Access-Control-Allow-Headers: Range, Accept, Origin, Content-Type\r\n\
         Access-Control-Expose-Headers: Content-Range, Content-Length, Accept-Ranges, Content-Type\r\n\
         Connection: keep-alive\r\n\r\n",
        content_type, file_len
    );

    stream.write_all(header.as_bytes()).await?;

    if method != "HEAD" {
        let mut file = File::open(&path).await?;
        tokio::io::copy(&mut file, &mut stream).await?;
    }

    Ok(())
}

fn resolve_file_path(given: &str) -> PathBuf {
    let p = PathBuf::from(given);
    if p.exists() {
        p
    } else {
        let in_p = Path::new("input").join(p.file_name().unwrap_or_default());
        if in_p.exists() {
            in_p
        } else {
            let upload_p = Path::new("input/uploads").join(p.file_name().unwrap_or_default());
            if upload_p.exists() {
                upload_p
            } else {
                p
            }
        }
    }
}

fn guess_content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "vtt" => "text/vtt; charset=utf-8",
        _ => "application/octet-stream",
    }
}
