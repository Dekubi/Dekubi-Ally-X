#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Installs dekubi-relay as a locked-down service on Ubuntu (e.g. an Oracle Cloud free VM).
# Run on the server, from this folder:  sudo bash setup.sh
set -euo pipefail
[ "$(id -u)" = 0 ] || { echo "run with sudo"; exit 1; }
cd "$(dirname "$0")"

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq build-essential curl iptables-persistent unattended-upgrades
# Security updates install themselves.
dpkg-reconfigure -f noninteractive unattended-upgrades

# Build as the invoking user (not root) with a local Rust toolchain.
U="${SUDO_USER:-ubuntu}"
sudo -u "$U" bash -c 'command -v cargo >/dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal'
sudo -u "$U" bash -c 'source "$HOME/.cargo/env" && cargo build --release --locked'
install -m 755 target/release/dekubi-relay /usr/local/bin/dekubi-relay

# A service with no user of its own, no writable disk, no new privileges.
cat > /etc/systemd/system/dekubi-relay.service <<'EOF'
[Unit]
Description=Dekubi Online relay
After=network-online.target

[Service]
ExecStart=/usr/local/bin/dekubi-relay 0.0.0.0:40001 0.0.0.0:40002
Restart=always
DynamicUser=yes
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_INET AF_INET6
RestrictNamespaces=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallFilter=@system-service
CapabilityBoundingSet=
MemoryMax=256M
StandardOutput=null

[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload
systemctl enable --now dekubi-relay

# Oracle's Ubuntu images block inbound ports in iptables too: open only the relay's two.
for rule in "-p udp --dport 40001" "-p tcp --dport 40002"; do
  iptables -C INPUT $rule -j ACCEPT 2>/dev/null || iptables -I INPUT 1 $rule -j ACCEPT
done
netfilter-persistent save

systemctl --no-pager status dekubi-relay | head -5
echo "Done. Lobby check from your PC: http://<this server's public IP>:40002/rooms"
