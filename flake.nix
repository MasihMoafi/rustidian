{
  description = "Rustidian, a native Markdown notebook for Linux";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};

      # Graphics, keyboard input and speech tempo
      runtimeLibs = with pkgs; [
        libGL
        libxkbcommon
        wayland
        libx11
        libxcursor
        libxi
        libxrandr
        libxinerama
        sonic
      ];
    in
    {
      packages.${system}.default = pkgs.rustPlatform.buildRustPackage {
        pname = "rustidian";
        version = (fromTOML (builtins.readFile ./Cargo.toml)).package.version;
        src = self;

        cargoLock.lockFile = ./Cargo.lock;

        nativeBuildInputs = with pkgs; [
          pkg-config
          makeWrapper
          python3
        ];
        buildInputs = runtimeLibs;

        # Some tests may need a display
        doCheck = false;

        postInstall = ''
          mkdir -p "$out/share/rustidian" "$out/share/doc/rustidian"
          cp -r demo-vault "$out/share/rustidian/"
          cp -r LICENSE THIRD_PARTY_NOTICES.txt assets/fonts/LICENSE-*.txt assets/fonts/drawing/LICENSE-*.txt docs/licenses "$out/share/doc/rustidian/"
          install -Dm644 packaging/flatpak/io.github.masihmoafi.rustidian.desktop \
            "$out/share/applications/io.github.masihmoafi.rustidian.desktop"
          install -Dm644 docs/brand/store-icon.png \
            "$out/share/icons/hicolor/256x256/apps/io.github.masihmoafi.rustidian.png"
        '';

        postFixup = ''
          # Hash the final plugin binaries and keep them beside the real executable.
          mv "$out/bin" "$out/libexec"
          bash scripts/stage-plugins.sh "$out/libexec" THIRD_PARTY_NOTICES.txt
          rm "$out/libexec"/rustidian-*-plugin
          mkdir -p "$out/bin"
          makeWrapper "$out/libexec/rustidian" "$out/bin/rustidian" \
            --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath runtimeLibs} \
            --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.zenity pkgs.dbus pkgs.glib pkgs.xdg-utils ]}
        '';

        meta = {
          description = "Native Markdown notebook for Linux";
          homepage = "https://github.com/MasihMoafi/rustidian";
          license = pkgs.lib.licenses.mit;
          mainProgram = "rustidian";
          platforms = [ system ];
        };
      };
      devShells.${system}.default = pkgs.mkShell {
        inputsFrom = [ self.packages.${system}.default ];
        packages = with pkgs; [
          clippy
          rustfmt
        ];
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;
      };
    };

}
