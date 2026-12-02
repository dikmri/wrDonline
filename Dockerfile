# wrD Online のサーバーだけを作って動かす（クライアントは各自のパソコンで動かす）。
# Render / Koyeb / Northflank / Fly.io など、Docker が動く無料の場所ならどこでも使える。
FROM rust:1-slim AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release -p wrd-server

FROM debian:bookworm-slim
RUN useradd --create-home wrd
USER wrd
WORKDIR /home/wrd
COPY --from=build /src/target/release/wrd-server /usr/local/bin/wrd-server
# ホストが PORT を渡す（渡さなければ 8080）。HTTP の GET には「OK」を返すので死活確認にも使える
ENV PORT=8080 WRD_SAVE_DIR=/home/wrd/saves
EXPOSE 8080
CMD ["wrd-server"]
