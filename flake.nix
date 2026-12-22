{
  description = "OpenArc, a web browser with a sidebar of Spaces and tabs";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      openarc = nixpkgs.legacyPackages.${system}.callPackage ./Packaging/nix/package.nix { };
    in
    {
      packages.${system} = {
        inherit openarc;
        default = openarc;
      };
      # Builds the package in `nix flake check`.
      checks.${system}.openarc = openarc;
      overlays.default = final: _: {
        openarc-browser = final.callPackage ./Packaging/nix/package.nix { };
      };
      formatter.${system} = nixpkgs.legacyPackages.${system}.nixfmt;
    };
}
