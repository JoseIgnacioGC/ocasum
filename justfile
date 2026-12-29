set windows-shell := ["pwsh.exe", "-NoLogo", "-Command"]

default:
    @just --list

ui:
    cd umbra-ui; cargo run

ui-dx:
    cd umbra-ui; (Get-Item src\main.rs).LastWriteTime = Get-Date; $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = "link.exe"; dx serve --hot-patch --platform desktop --always-on-top false

ui-watch:
    cd umbra-ui; cargo watch -x run

ui-run:
    cd umbra-ui; cargo run

daemon:
    cd umbra-daemon; cargo watch -x run

daemon-run:
    cd umbra-daemon; cargo run

build:
    cd umbra-daemon; cargo build --release
    cd umbra-ui; cargo build --release

deploy: build stop
    $dst = "$env:LOCALAPPDATA\Programs\Umbra"; New-Item -ItemType Directory -Path $dst -Force | Out-Null; Copy-Item "umbra-daemon\target\release\umbra-daemon.exe" "$dst\umbra-daemon.exe" -Force; Copy-Item "umbra-ui\target\release\umbra-ui.exe" "$dst\umbra-ui.exe" -Force; Copy-Item "assets\umbra.ico" "$dst\umbra.ico" -Force

start:
    Start-Process "$env:LOCALAPPDATA\Programs\Umbra\umbra-ui.exe"

stop:
    Get-Process umbra-daemon, umbra-ui -ErrorAction SilentlyContinue | Stop-Process -Force

clean:
    cd umbra-daemon; cargo clean
    cd umbra-ui; cargo clean
