"""Local APK resource report. No APK code is run or uploaded."""
import io
import json
from pathlib import Path
import re
import subprocess
import sys
from threading import Timer
import xml.etree.ElementTree as ET
from zipfile import ZipFile


def jadx_keys(jar, apk):
    with subprocess.Popen(
        ["java", "-Xmx1536m", "-jar", jar, "--apk", apk, "--resources", "lite"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        encoding="utf-8",
    ) as proc:
        timer = Timer(90, proc.kill)
        timer.start()

        def call(method, params, seq=None):
            msg = dict(jsonrpc="2.0", method=method, params=params)
            if seq is not None:
                msg["id"] = seq
            print(json.dumps(msg), file=proc.stdin, flush=True)
            if seq is None:
                return
            for line in proc.stdout:
                if not line.startswith("{"):
                    continue
                reply = json.loads(line)
                if reply.get("id") == seq:
                    if "error" in reply:
                        raise ValueError(reply["error"])
                    return reply["result"]
            raise ValueError("JADX không phản hồi hoặc quá 90 giây")

        try:
            call("initialize", dict(protocolVersion="2025-06-18", capabilities={},
                 clientInfo=dict(name="android-dashboard", version="1")), 1)
            call("notifications/initialized", {})
            reply = call("tools/call", dict(name="get_strings", arguments={"limit": 5000}), 2)
            data = json.loads(reply["content"][0]["text"])
            return {item["name"] for item in data["items"]}
        finally:
            timer.cancel()
            proc.kill()


def read_member(archive, name):
    if archive.getinfo(name).file_size > 32 * 1024 * 1024:
        raise ValueError("Module theme vượt 32 MiB")
    return archive.read(name)


def overlay(path, package):
    with ZipFile(path) as theme:
        if package not in theme.namelist():
            return None
        with ZipFile(io.BytesIO(read_member(theme, package))) as module:
            xml = read_member(module, "theme_values.xml")
            return {s.attrib["name"]: "".join(s.itertext())
                    for s in ET.fromstring(xml).findall("string") if "name" in s.attrib}


def report(cli, apk, mtz, jar, output):
    apk = Path(apk).resolve(strict=True)
    if apk.suffix.lower() != ".apk" or not apk.is_file():
        raise ValueError("Chọn một tệp APK")
    cmd = [cli, "--deep", "--format", "json", "android-resources-read",
           "--path", str(apk), "--type-name", "string", "--limit", "1",
           "--only-locales", '["default","vi","vi-rVN","en","en-rUS"]']
    run = subprocess.run(cmd, capture_output=True, timeout=90)
    if run.returncode:
        raise ValueError((run.stderr or run.stdout).decode("utf8", "replace")[:500])
    doc = json.loads(run.stdout)
    data = doc["result"]
    package = next((p["name"] for p in data["packages"] if p["id"] == 127),
                   data["packages"][0]["name"])
    tables = data["strings"]
    base = tables.get("default", {})
    vi = {**tables.get("vi", {}), **tables.get("vi-rVN", {})}
    warnings = [x["message"] for x in doc["limitations"] if x["code"] != "references_unresolved"]
    theme = None
    if mtz:
        try:
            theme = overlay(mtz, package)
            if theme is None:
                warnings.append("MTZ không chứa module " + package)
        except Exception as exc:
            warnings.append("MTZ: " + str(exc))
    missing = sorted(base.keys() - vi.keys() - (theme or {}).keys())
    arabic = {loc: sorted(k for k, v in values.items() if re.search("[؀-ۿ]", v))
              for loc, values in {"default": base, "vi": vi, "theme": theme or {}}.items()}
    result = dict(package=package, apk=apk.name, locales=data["locales"], warnings=warnings,
                  default_count=len(base), vi_count=len(vi), theme_count=len(theme or {}),
                  theme_matched=len(base.keys() & (theme or {}).keys()),
                  missing_explicit_vi={k: base[k] for k in missing}, arabic_keys=arabic)
    lines = [f"{package} · Mặc định {len(base)} · vi {len(vi)} · MTZ khớp {result['theme_matched']}",
             f"Chưa có khóa vi/MTZ riêng: {len(missing)} · Chứa chữ Ả Rập: {sum(map(len, arabic.values()))}"]
    if jar:
        try:
            keys = jadx_keys(jar, apk)
            result["jadx"] = dict(sample=len(keys), matched=len(keys & base.keys()))
            lines.append(f"JADX MCP: {len(keys)} khóa, {len(keys & base.keys())} khớp bảng mặc định")
        except Exception as exc:
            warnings.append("JADX MCP: " + str(exc)[:250])
    with open(output, "x", encoding="utf8") as file:
        json.dump(result, file, ensure_ascii=False, indent=2)
    print(*lines, *warnings, output, sep="\n")


if __name__ == "__main__":
    try:
        report(*sys.argv[1:])
    except Exception as error:
        sys.exit(str(error))
