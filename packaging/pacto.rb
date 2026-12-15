# Homebrew formula. Submitted to homebrew-core once a release exists; the sha256 values are the
# release archives', filled in by whoever submits it.
#
# Z3 comes from Homebrew's own formula, which is newer than the 5.1.0 Pacto pins. Measured: 5.5.0
# proves the same bodies as 5.1.0 and is faster. `pacto doctor` reports which one is in use.
class Pacto < Formula
  desc "Specification language for code written by AI: you write the contract, a model writes the implementation, a verifier decides"
  homepage "https://github.com/edinsonjohender/pacto-lang"
  license any_of: ["MIT", "Apache-2.0"]
  version "0.2.1"

  depends_on "z3"

  on_macos do
    on_arm do
      url "https://github.com/edinsonjohender/pacto-lang/releases/download/v0.2.1/pacto-v0.2.1-aarch64-apple-darwin.tar.gz"
      sha256 "470c46c0fbe2d11a920dffe1442e72978be31e0b816edb981862a614e15c5c62"
    end
    on_intel do
      url "https://github.com/edinsonjohender/pacto-lang/releases/download/v0.2.1/pacto-v0.2.1-x86_64-apple-darwin.tar.gz"
      sha256 "fdab89b224b2ab6e1798c1973f187457589ac06a62c7f10e6f4a30d4cc072aed"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/edinsonjohender/pacto-lang/releases/download/v0.2.1/pacto-v0.2.1-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "cd06d45a2a30459fda4edd1df2231c7d306c7644ad469deb3f8ac35f1896a1bf"
    end
    on_intel do
      url "https://github.com/edinsonjohender/pacto-lang/releases/download/v0.2.1/pacto-v0.2.1-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "ec55d84bf9a329a02c1df9e571cd6a74a445199f117603e0a3019db56ea6ad29"
    end
  end

  def install
    bin.install "pacto"
    # Z3 is the formula's dependency, not the one in the archive.
    doc.install "README.md"
  end

  test do
    assert_match "pacto #{version}", shell_output("#{bin}/pacto --version")
    # doctor exits 0 only when it finds both a solver it accepts and rustc.
    assert_match "solver", shell_output("#{bin}/pacto doctor", 1)
  end
end
