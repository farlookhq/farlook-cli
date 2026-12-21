FROM --platform=linux/amd64 rust:1.100-bookworm AS cli_amd64
WORKDIR /app
RUN rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl \
    x86_64-apple-darwin aarch64-apple-darwin \
    x86_64-pc-windows-gnullvm aarch64-pc-windows-gnullvm
RUN apt-get update && apt-get install -y --no-install-recommends clang llvm \
    && curl -fsSL https://ziglang.org/download/0.14.1/zig-x86_64-linux-0.14.1.tar.xz -o /tmp/zig.tar.xz \
    && echo "24aeeec8af16c381934a6cd7d95c807a8cb2cf7df9fa40d359aa884195c4716c  /tmp/zig.tar.xz" | sha256sum -c - \
    && mkdir /opt/zig && tar -xJf /tmp/zig.tar.xz -C /opt/zig --strip-components=1 \
    && rm /tmp/zig.tar.xz && cargo install --locked cargo-zigbuild --version 0.20.1
RUN curl -fsSL https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/llvm-mingw-20261215-ucrt-ubuntu-22.04-x86_64.tar.xz -o /tmp/llvm.tar.xz \
    && echo "7f4e94c4c3a22644d55d161c15c3c0cb4aae2373a83af87e460bb8c0af7058be  /tmp/llvm.tar.xz" | sha256sum -c - \
    && mkdir /opt/mingw && tar -xJf /tmp/llvm.tar.xz -C /opt/mingw --strip-components=1 \
    && rm /tmp/llvm.tar.xz
ENV PATH="/opt/zig:${PATH}:/opt/mingw/bin"
COPY cli ./cli
RUN --mount=type=cache,target=/app/cli/target sh cli/build.sh /dist
