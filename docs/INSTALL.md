# Installing Mechwright Studio

Pick your computer: [Windows](#windows) · [Mac](#mac) · [Linux](#linux)

You do not need to know anything about programming, and nothing else has to be installed first.

## Windows

For Windows 10 and 11, 64-bit.

**1. Download.** Click this link: **[Mechwright-Setup.exe](https://github.com/GeekatplayStudio/Mechwright/releases/latest/download/Mechwright-Setup.exe)**. The file goes to your Downloads folder.

**2. Open it.** Click the file in the browser's download list, or double-click it in the Downloads folder.

**3. If Windows shows a blue window** saying "Windows protected your PC", click **More info**, then **Run anyway**. Windows says this about every program it has not seen on many computers yet.

**4. Click Next, then Finish.** There is nothing to choose, and the program starts by itself.

![The setup program](images/setup.png)

From now on, start it with the **Mechwright Studio** icon on your desktop or in the Start menu. A double click on a project (`.gpb`) opens it too.

It is installed for you only, so Windows asks for no administrator password.

## Mac

For Macs with an Apple chip (M1 and later) and with an Intel chip.

**1. Open Terminal.** Press Command and Space together, type `Terminal`, press Enter.

**2. Copy this line, paste it into Terminal, and press Enter:**

```
curl -fsSL https://raw.githubusercontent.com/GeekatplayStudio/Mechwright/main/install.sh | bash
```

**3. Wait for the word Done.**

Start it like any other program: press Command and Space, type `Mechwright`, press Enter. It is in the Applications folder inside your home folder.

## Linux

For 64-bit Ubuntu, Debian, Fedora, Arch, openSUSE and systems based on them.

**1. Open a terminal.** On most systems: Ctrl+Alt+T.

**2. Copy this line, paste it with Ctrl+Shift+V, and press Enter:**

```
curl -fsSL https://raw.githubusercontent.com/GeekatplayStudio/Mechwright/main/install.sh | bash
```

If it asks for your password, it needs to add a system library. Nothing shows while you type the password; that is normal.

**3. Wait for the word Done.** Then open your list of applications and type `Mechwright`.

If there is no ready program for your computer, the same line builds one, which takes much longer. Leave it alone until it says Done.

## Updating

The program looks for a new version once a day and asks before it changes anything. To look at once: Help → **Check for updates**. Doing the installation again also brings the newest version. Your projects and settings stay.

## Removing

| | |
|---|---|
| Windows | Settings → Apps → Installed apps → Mechwright Studio → Uninstall |
| Mac, Linux | `curl -fsSL https://raw.githubusercontent.com/GeekatplayStudio/Mechwright/main/install.sh \| bash -s -- --uninstall` |

Your projects and settings are kept.

## When something does not work

| What you see | What to do |
|---|---|
| The browser says the file "is not commonly downloaded" | Choose **Keep** in the browser's download list (in Edge: the three dots, then Keep, then Show more, Keep anyway). |
| "Windows protected your PC" | Click **More info**, then **Run anyway**. |
| The setup program says a file is in use | Close Mechwright Studio, then click Try again. |
| The window stays empty, or the program closes at once | Update the driver of your graphics card. The program needs a card with DirectX 12, Vulkan or Metal, which nearly every computer since 2016 has. |
| Terminal says `curl: command not found` | Install curl first, on Ubuntu and Debian with `sudo apt install curl`, then paste the line again. |
| Anything else | [Tell us what you see](https://github.com/GeekatplayStudio/Mechwright/issues), best with a picture of the message. |

## For developers: building it yourself

You need this repository on your computer: the green **Code** button → Download ZIP, or `git clone`.

| System | In the project folder |
|---|---|
| Windows | `install.bat -Build` |
| Mac, Linux | `./install.sh --build` |

This installs the tools for building too, when they are missing: Rust, and the Microsoft C++ build tools on Windows (a large download), Apple's command line tools on a Mac, or a C compiler and the window libraries on Linux. `install.bat` and `./install.sh` without a word after them fetch the ready program and build only when there is none.

With Rust already there:

```
cargo run --release -p mechwright
cargo run --release -p mechwright -- samples/demo.gpb
```

### Making a release

Set `version` in `Cargo.toml`, commit, then push a tag with the same number:

```
git tag v0.4.1
git push origin v0.4.1
```

GitHub builds the setup program for Windows and the programs for Mac and Linux, and publishes them together. The links on this page always lead to the newest release.
