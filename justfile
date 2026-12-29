set windows-shell := ["pwsh.exe", "-NoLogo", "-Command"]

default:
    @just --list

ui:
    cd ocasum-ui; cargo run

ui-watch:
    cd ocasum-ui; cargo watch -x run

ui-run:
    cd ocasum-ui; cargo run

daemon:
    cd ocasum-daemon; cargo watch -x run

daemon-run:
    cd ocasum-daemon; cargo run

build:
    cd ocasum-daemon; cargo build --release
    cd ocasum-ui; cargo build --release

deploy: build stop
    $dst = "$env:LOCALAPPDATA\Programs\Ocasum"; New-Item -ItemType Directory -Path $dst -Force | Out-Null; Copy-Item "ocasum-daemon\target\release\ocasum-daemon.exe" "$dst\ocasum-daemon.exe" -Force; Copy-Item "ocasum-ui\target\release\ocasum-ui.exe" "$dst\ocasum-ui.exe" -Force; Copy-Item "assets\ocasum.ico" "$dst\ocasum.ico" -Force

start:
    Start-Process "$env:LOCALAPPDATA\Programs\Ocasum\ocasum-ui.exe"

stop:
    Get-Process ocasum-daemon, ocasum-ui -ErrorAction SilentlyContinue | Stop-Process -Force

clean:
    cd ocasum-daemon; cargo clean
    cd ocasum-ui; cargo clean
