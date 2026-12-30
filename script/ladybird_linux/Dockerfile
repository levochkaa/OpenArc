# Ubuntu 22.04 (the build host's glibc) with the newer toolchain Ladybird needs: clang 22 for Ladybird (gcc 14 leaves
# consteval constructors out of LibWeb), gcc 14 for vcpkg's ports and its C++ library for both, and CMake 3.30+.
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y software-properties-common gpg-agent wget ca-certificates curl git \
 && add-apt-repository -y ppa:ubuntu-toolchain-r/test \
 && wget -qO - https://apt.kitware.com/keys/kitware-archive-latest.asc | gpg --dearmor > /usr/share/keyrings/kitware.gpg \
 && echo "deb [signed-by=/usr/share/keyrings/kitware.gpg] https://apt.kitware.com/ubuntu/ jammy main" > /etc/apt/sources.list.d/kitware.list \
 && wget -qO - https://apt.llvm.org/llvm-snapshot.gpg.key | gpg --dearmor > /usr/share/keyrings/llvm.gpg \
 && echo "deb [signed-by=/usr/share/keyrings/llvm.gpg] http://apt.llvm.org/jammy/ llvm-toolchain-jammy-22 main" > /etc/apt/sources.list.d/llvm.list \
 && apt-get update && apt-get install -y g++-14 gcc-14 libstdc++-14-dev clang-22 lld-22 cmake autoconf autoconf-archive automake build-essential \
    libdrm-dev libgl1-mesa-dev libncurses-dev libpipewire-0.3-dev libpulse-dev libtool libwayland-dev libxcb-icccm4-dev \
    libx11-dev libxext-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-xcb-dev libxcursor-dev libvulkan-dev glslang-tools nasm ninja-build pkg-config python3-venv python3-pip tar unzip zip \
    fonts-liberation2 patchelf bison flex gperf libltdl-dev \
 && rm -rf /var/lib/apt/lists/*
# Rust where any user reads it: the build runs as the host's user (script/ladybird_linux.sh passes its ids).
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain 1.98.0 --profile minimal --no-modify-path \
 && chmod -R a+rwX /opt/rustup /opt/cargo
ENV PATH=/opt/cargo/bin:$PATH HOME=/tmp CC=gcc-14 CXX=g++-14
# GNU make 4.4 for the fifo jobserver Ladybird's dependency build hands vcpkg's make ports (Ubuntu 22.04 has 4.3).
RUN cd /tmp && curl -sSfLO https://ftp.gnu.org/gnu/make/make-4.4.1.tar.gz && tar xf make-4.4.1.tar.gz && cd make-4.4.1 \
 && ./configure --prefix=/usr/local >/dev/null && make -j8 >/dev/null && make install >/dev/null && cd / && rm -rf /tmp/make-4.4.1*
# Ladybird checks the first gmake on PATH too, which would be Ubuntu's 4.3.
RUN ln -sf make /usr/local/bin/gmake

# Jammy's libdrm 2.4.113 encodes the vendor in the top byte with fourcc_mod_code
# but lacks the inverse helper used by LibGfx. Prefer the system helper when present.
RUN mkdir -p /usr/local/include/libdrm && printf '%s\n' \
    '#include_next <libdrm/drm_fourcc.h>' \
    '#ifndef fourcc_mod_get_vendor' \
    '#define fourcc_mod_get_vendor(modifier) (((modifier) >> 56) & 0xff)' \
    '#endif' > /usr/local/include/libdrm/drm_fourcc.h
