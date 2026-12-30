#!/bin/bash
# Installs and removes Spee on clean systems. Needs dist/ from tools/package.sh.
cd "$(dirname "$0")/../.."; W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
script='
ok() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fi; }
find / -xdev \( -path /proc -o -path /tmp -o -path /var \) -prune -o -type f -print 2>/dev/null | sort > /tmp/before
runuser -u me -- env HOME=/home/me SPEE_FROM=file:///s/dist sh /s/install.sh > /tmp/log 2>&1; cat /tmp/log | tail -1
ok "script: runs" "runuser -u me -- /home/me/.local/bin/spee --version | grep -q ^spee"
ok "script: menu, autostart, KDE entry" "ls /home/me/.config/autostart/org.spee.Spee.desktop /home/me/.local/share/applications/org.spee.{Spee,InputMethod}.desktop > /dev/null"
ok "script: icons" "[ -s /home/me/.local/share/icons/hicolor/48x48/apps/org.spee.Spee.png ] && [ -s /home/me/.local/share/icons/hicolor/scalable/apps/org.spee.Spee.svg ]"
runuser -u me -- env HOME=/home/me sh -c "SPEE_FROM=file:///s/dist sh /s/install.sh" > /tmp/log 2>&1
ok "script: installing twice is fine" "grep -q installed /tmp/log"
runuser -u me -- sh -c "echo Hidden=true >> /home/me/.config/autostart/org.spee.Spee.desktop; mkdir -p /home/me/.local/share/spee/languages; echo x > /home/me/.local/share/spee/languages/ar.tzf"
runuser -u me -- env HOME=/home/me sh -c "SPEE_FROM=file:///s/dist sh /s/install.sh" > /tmp/log 2>&1
ok "script: installing again keeps languages and autostart as they were" "grep -q Hidden /home/me/.config/autostart/org.spee.Spee.desktop && [ -e /home/me/.local/share/spee/languages/ar.tzf ]"
runuser -u me -- env HOME=/home/me /home/me/.local/bin/spee --uninstall
find / -xdev \( -path /proc -o -path /tmp -o -path /var \) -prune -o -type f -print 2>/dev/null | sort > /tmp/after
ok "script: nothing left behind" "diff /tmp/before /tmp/after"
'
deb='
apt-get install -y -qq --no-install-recommends /s/dist/spee_*_amd64.deb > /tmp/log 2>&1 || tail -3 /tmp/log
ok "deb: runs" "runuser -u me -- spee --version | grep -q ^spee"
ok "deb: icons" "[ -s /usr/share/icons/hicolor/48x48/apps/org.spee.Spee.png ]"
apt-get purge -y -qq spee > /dev/null 2>&1
ok "deb: nothing left behind" "! ls /usr/lib/spee /usr/bin/spee /etc/xdg/autostart/org.spee.Spee.desktop /usr/share/applications/org.spee* /usr/share/icons/hicolor/*/apps/org.spee* 2>/dev/null | grep ."
'
rpm='
dnf install -y -q /s/dist/spee-*.x86_64.rpm > /tmp/log 2>&1 || tail -3 /tmp/log
ok "rpm: runs" "runuser -u me -- spee --version | grep -q ^spee"
ok "rpm: icons, menu, autostart" "ls /usr/share/icons/hicolor/48x48/apps/org.spee.Spee.png /usr/share/applications/org.spee.Spee.desktop /etc/xdg/autostart/org.spee.Spee.desktop > /dev/null"
dnf remove -y -q spee > /dev/null 2>&1
ok "rpm: nothing left behind" "! ls -d /usr/lib/spee /usr/bin/spee /etc/xdg/autostart/org.spee.Spee.desktop /usr/share/applications/org.spee* /usr/share/icons/hicolor/*/apps/org.spee* 2>/dev/null | grep ."
'
sys() {
  docker run --rm -v "$PWD:/s:ro" "$1" bash -c "($2) > /tmp/setup 2>&1 || tail -3 /tmp/setup; useradd -m me; $script $3" > "$W/$4" 2>&1; sed "s/^/$4: /" "$W/$4"
}
D='apt-get update -qq; DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends curl libpulse0 libfontconfig1'
sys ubuntu:22.04 "$D" "$deb" ubuntu-22 &
sys ubuntu:26.04 "$D" "$deb" ubuntu-26 &
sys debian:12 "$D" "$deb" debian-12 &
sys fedora:latest 'dnf install -y -q pulseaudio-libs fontconfig diffutils util-linux tar' "$rpm" fedora &
sys archlinux:latest 'pacman -Sy --noconfirm libpulse fontconfig diffutils' '' arch &
docker run --rm -v "$PWD:/s:ro" ubuntu:20.04 bash -c "$D > /dev/null 2>&1; useradd -m me; runuser -u me -- env HOME=/home/me SPEE_FROM=file:///s/dist sh /s/install.sh 2>&1 | grep -q 'too old' && [ ! -e /home/me/.local/share/spee ] && echo 'ubuntu-20: ok   too old: explained, nothing installed' || echo 'ubuntu-20: FAIL too old'" &
wait
