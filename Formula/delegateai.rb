class Delegateai < Formula
  desc "Control Claude Code and Codex on your Mac from Telegram"
  homepage "https://github.com/Ynn622/DeleGateAI"
  url "https://github.com/Ynn622/DeleGateAI/releases/download/v0.13.0/DeleGateAI-0.13.0-macos.tar.gz"
  sha256 "5af56ec1eca30d52843aa6ff01dbb8039ed2ad4554cdfe509da217a8c39fc109"
  license "MIT"

  depends_on macos: :ventura

  def install
    # Homebrew has already stepped into the only folder of the archive, the app.
    (prefix/"DeleGateAI.app").install Dir["*"]
    (bin/"delegateai").write <<~SH
      #!/bin/sh
      exec open "#{opt_prefix}/DeleGateAI.app"
    SH
  end

  def caveats
    <<~EOS
      Start it with:
        delegateai
      To start it with your Mac, tick 「登入時自動啟動」 in its menu.

      This build is not notarized by Apple. After an upgrade, quit and start it
      again. macOS may then ask once more for access to the keychain.
    EOS
  end

  test do
    system "codesign", "--verify", "--strict", prefix/"DeleGateAI.app"
  end
end
