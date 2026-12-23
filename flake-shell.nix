{
  pkgs,
  project-name,
  rustToolchain,
  ...
}:
{
  default = pkgs.mkShell {
    buildInputs = [
      (rustToolchain.override {
        extensions = [
          "rust-analyzer"
          "rust-src"
        ];
      })
      # Cargo.lock の wasm-bindgen と同じ版にそろえる（flake-packages.nix を見よ）
      pkgs.wasm-bindgen-cli
      pkgs.nodejs_26
      pkgs.typescript
      pkgs.git
      # Nix の使われていない let を消す（scripts/autofix.sh。CI の autofix.yml も devShell から使う）
      pkgs.deadnix
    ];

    PROJECT_NAME = project-name;
  };
}
