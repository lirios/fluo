FROM registry.fedoraproject.org/fedora:rawhide

RUN dnf install -y \
        cargo rust-src rustfmt clippy \
        mold clang gcc gcc-c++ gdb git pkgconf-pkg-config python3 \
        libxkbcommon-devel wayland-devel libxcrypt-devel pango-devel cairo-devel cairo-gobject-devel dbus-daemon mesa-libEGL mesa-dri-drivers \
        libdrm-devel libdisplay-info-devel libinput-devel mesa-libgbm-devel systemd-devel \
        pulseaudio-libs-devel pipewire pipewire-pulseaudio wireplumber pulseaudio-utils \
        qt6-qtdeclarative-devel qt6-qtshadertools-devel qt6-qtwayland quickshell \
        shadow-utils sudo \
    && dnf clean all \
    && useradd --create-home --shell /bin/bash vscode \
    && echo 'vscode ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/vscode \
    && chmod 0440 /etc/sudoers.d/vscode
