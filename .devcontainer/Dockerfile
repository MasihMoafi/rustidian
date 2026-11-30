FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        desktop-file-utils \
        fontconfig \
        fonts-dejavu-core \
        fonts-liberation \
        git \
        libegl1-mesa-dev \
        libgl1-mesa-dri \
        libsonic0 \
        libwayland-dev \
        libx11-dev \
        libxcursor-dev \
        libxi-dev \
        libxinerama-dev \
        libxkbcommon-dev \
        libxkbcommon-x11-0 \
        libxrandr-dev \
        openbox \
        pkg-config \
        pre-commit \
        python3 \
        python3-pil \
        python3-pip \
        python3-xlib \
        python3-yaml \
        x11-utils \
        x11-xserver-utils \
        xclip \
        xdg-utils \
        xdotool \
        xvfb \
        zenity \
    && rm -rf /var/lib/apt/lists/*

COPY rust-toolchain.toml /tmp/rust-toolchain.toml
USER ubuntu
RUN toolchain="$(sed -n 's/^channel = "\([^"]*\)"/\1/p' /tmp/rust-toolchain.toml)" \
    && curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --profile minimal --default-toolchain "$toolchain" --component rustfmt --component clippy
ENV PATH="/home/ubuntu/.cargo/bin:${PATH}"

WORKDIR /workspaces/rustidian
