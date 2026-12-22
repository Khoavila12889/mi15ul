"""Wi-Fi ADB pairing module - wrapper for Rust adb-client pair_and_connect_wireless_device."""

from __future__ import annotations

import subprocess
import sys
import json
import os
import shutil
from pathlib import Path


def _find_dashboard_binary() -> Path | None:
    """Locate the Rust android-dashboard binary in common build locations."""
    base_dir = Path(__file__).resolve().parent
    env_bin = os.environ.get("ANDROID_DASHBOARD_BIN", "").strip()
    candidates = []
    if env_bin:
        candidates.append(Path(env_bin))
    for root in (base_dir.parent, base_dir.parent.parent, base_dir):
        for profile in ("release", "debug"):
            candidates.append(root / "target" / profile / "android-dashboard.exe")
    on_path = shutil.which("android-dashboard")
    if on_path:
        candidates.append(Path(on_path))
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    return None


def pair_and_connect_wireless_device(
    adb_bin: str | None,
    host_or_pair_endpoint: str,
    pair_port_input: str,
    pairing_code_input: str,
    connect_port_input: str,
) -> dict:
    """
    Call Rust adb-client to pair and connect via Wi-Fi.
    Returns dict with: ok, endpoint, paired, connected, message, raw_output
    """
    rust_bin = _find_dashboard_binary()
    if rust_bin is None:
        return {
            "ok": False,
            "endpoint": None,
            "paired": False,
            "connected": False,
            "message": "Không tìm thấy android-dashboard binary. Hãy build: cargo build --release "
            "hoặc đặt biến môi trường ANDROID_DASHBOARD_BIN tới file exe.",
            "raw_output": "",
        }
    
    try:
        cmd = [str(rust_bin), "--cli", "wifi-pair", host_or_pair_endpoint, pair_port_input, pairing_code_input]
        if connect_port_input:
            cmd.extend(["--connect-port", connect_port_input])
        
        result = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            timeout=60,
        )
        
        # Parse output
        output = result.stdout + result.stderr
        
        if result.returncode == 0:
            return {
                "ok": True,
                "endpoint": f"{host_or_pair_endpoint}:{pair_port_input}",
                "paired": True,
                "connected": True,
                "message": output.strip(),
                "raw_output": output,
            }
        else:
            return {
                "ok": False,
                "endpoint": None,
                "paired": False,
                "connected": False,
                "message": output.strip(),
                "raw_output": output,
            }
            
    except subprocess.TimeoutExpired:
        return {
            "ok": False,
            "endpoint": None,
            "paired": False,
            "connected": False,
            "message": "Ghép đôi Wi-Fi vượt quá thời gian chờ (60s).",
            "raw_output": "",
        }


if __name__ == "__main__":
    # Simple test
    result = pair_and_connect_wireless_device(
        adb_bin=None,
        host_or_pair_endpoint="10.0.1.135",
        pair_port_input="46369",
        pairing_code_input="466377",
        connect_port_input="46370",
    )
    print(json.dumps(result, indent=2))
