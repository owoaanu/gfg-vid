"""
Launcher for the Interactive Web Review Dashboard.
Spins up a lightweight local FastAPI server on http://127.0.0.1:8765
"""

import argparse
import os
import sys
import webbrowser
from pathlib import Path

# Ensure virtual environment python is used if present
venv_python = Path(__file__).parent / ".venv" / "bin" / "python"
if venv_python.exists() and Path(sys.executable).resolve() != venv_python.resolve():
    os.execv(str(venv_python), [str(venv_python)] + sys.argv)

import uvicorn
from core.state_store import StateStore
from gui.web.server import create_app


def main():
    parser = argparse.ArgumentParser(description="Launch Interactive Web Review Dashboard")
    parser.add_argument("--episode", type=int, default=1, help="Episode number to review (default: 1)")
    parser.add_argument("--host", type=str, default="127.0.0.1", help="Host interface (default: 127.0.0.1)")
    parser.add_argument("--port", type=int, default=8765, help="Port to listen on (default: 8765)")
    parser.add_argument("--no-browser", action="store_true", help="Do not automatically open default browser")
    args = parser.parse_args()

    store = StateStore()
    state = store.load_state(args.episode)

    url = f"http://{args.host}:{args.port}"
    print(f"\n========================================================")
    print(f"  🎬 Video Pipeline Studio (Episode {args.episode})")
    print(f"  🌐 URL: {url}")
    if not state:
        print(f"  ✨ No analysis found yet. Opening Ingestion Studio directly...")
    print(f"  Press Ctrl+C to stop the studio server")
    print(f"========================================================\n")

    if not args.no_browser:
        try:
            webbrowser.open(url)
        except Exception:
            pass

    app = create_app(episode_id=args.episode, state_store=store)
    uvicorn.run(app, host=args.host, port=args.port, log_level="info")


if __name__ == "__main__":
    main()
