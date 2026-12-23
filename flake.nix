{
  description = "Rustidian, a native Markdown notebook for Linux";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};

      # Libraries egui loads at runtime
      runtimeLibs = with pkgs; [
        libGL
        libxkbcommon
        wayland
        libx11
        libxcursor
        libxi
        libxrandr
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
        ];
        buildInputs = runtimeLibs;

        # Some tests may need a display
        doCheck = false;

        postFixup = ''
          wrapProgram $out/bin/rustidian \
            --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath runtimeLibs} \
            --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.zenity ]}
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
