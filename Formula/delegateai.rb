class Delegateai < Formula
  desc "Control Claude Code and Codex on your Mac from Telegram"
  homepage "https://github.com/Ynn622/DeleGateAI"
  url "https://github.com/Ynn622/DeleGateAI/releases/download/v0.10.1/DeleGateAI-0.10.1-macos.tar.gz"
  sha256 "60b99dc5d3767555ed0629f23034cc4743ea0aff0b78661dc1d9ab268428da79"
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
