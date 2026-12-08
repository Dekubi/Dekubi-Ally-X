# dekubi-relay — Dekubi Online room server

Rooms with 6-character codes (up to 8 players), a public lobby list, and UDP forwarding
so nobody needs to open router ports. Players' IP addresses are never shown to each
other or in the lobby; nothing is logged or written to disk.

- UDP `40001`: game traffic (protocol at the top of `src/main.rs`).
- TCP `40002`: `GET /rooms` — public rooms as JSON (code, name, host nickname, players).

## Free Oracle Cloud server (one time, ~15 minutes)

1. Sign up at cloud.oracle.com (Always Free; needs your own card for identity, no charge).
2. **Create a VM instance**: image *Canonical Ubuntu 24.04*, shape *VM.Standard.A1.Flex*
   (1 OCPU / 6 GB is plenty) or *VM.Standard.E2.1.Micro*. Pick the region closest to your players.
   Under *Add SSH keys* choose *Generate a key pair* and **download the private key** (keep it private;
   never share it or put it in the game folder).
3. **Open the ports**: instance → *Subnet* → *Security list* → *Add ingress rules*:
   - Source `0.0.0.0/0`, **UDP**, destination port `40001`
   - Source `0.0.0.0/0`, **TCP**, destination port `40002`
4. From PowerShell on your PC (replace the key path and IP):
   ```powershell
   cd "C:\Users\User\Dekubi Box Project\Dekubi-Larp\tools\dekubi-relay"
   ssh -i C:\path\to\key.key ubuntu@<IP> "mkdir -p dekubi-relay"
   scp -i C:\path\to\key.key -r src Cargo.toml Cargo.lock setup.sh ubuntu@<IP>:~/dekubi-relay/
   ssh -i C:\path\to\key.key ubuntu@<IP> "cd dekubi-relay && sudo bash setup.sh"
   ```
5. Check: open `http://<IP>:40002/rooms` in a browser — `[]` means it is running.

## What keeps it safe

- Joining needs a cookie the server sends only to your real address: nobody can join a room
  pretending to be someone else's IP, or bounce traffic at other people.
- Per-IP limits on packets and on host/join tries (room codes cannot be guessed by brute force).
- Only the player a state packet names, from that player's address, can send for them.
- Runs as a throwaway system user with no disk access (`setup.sh`), automatic security updates,
  and only ports 40001/udp and 40002/tcp opened.
- Not hidden from anyone: room names and nicknames in public rooms are visible in the lobby —
  pick ones that do not identify you. Private rooms never show up.
