set windows-shell := ["pwsh.exe", "-NoLogo", "-Command"]

default:
    @just --list

ui:
    cargo run -p ocasum-ui

ui-watch:
    cargo watch -x "run -p ocasum-ui"

ui-run:
    cargo run -p ocasum-ui

daemon:
    cargo watch -x "run -p ocasum-daemon"

daemon-run:
    cargo run -p ocasum-daemon

build:
    cargo build --workspace --release

build-dev-control:
    cargo build -p ocasum-daemon -p ocasum-ui -p ocasum-ctl --features dev-control

schema:
    cargo run -p ocasum-ctl -- config write-schema schemas/config.schema.json

deploy: build stop
    $dst = "$env:LOCALAPPDATA\Programs\Ocasum"; New-Item -ItemType Directory -Path $dst -Force | Out-Null; Copy-Item "target\release\ocasum-daemon.exe" "$dst\ocasum-daemon.exe" -Force; Copy-Item "target\release\ocasum-ui.exe" "$dst\ocasum-ui.exe" -Force; Copy-Item "target\release\ocasum-ctl.exe" "$dst\ocasum-ctl.exe" -Force; Copy-Item "assets\ocasum.ico" "$dst\ocasum.ico" -Force

start:
    Start-Process "$env:LOCALAPPDATA\Programs\Ocasum\ocasum-ui.exe"

stop:
    Get-Process ocasum-daemon, ocasum-ui -ErrorAction SilentlyContinue | Stop-Process -Force

clean:
    cargo clean
