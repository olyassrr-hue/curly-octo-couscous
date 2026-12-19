SM64 HD - download steps
========================

GitHub blocks single files over 100 MB. So the big sm64hd.zip is split into
3 parts in this folder:

  sm64hd.zip.000  (80 MB)
  sm64hd.zip.001  (80 MB)
  sm64hd.zip.002  (58 MB)

How to get the game on Windows:

1. Delete old SM64 HD files and old parts first.
2. Download all 3 part files and rejoin.bat.
   Put them in the same folder.
3. Double-click rejoin.bat.
   It joins the parts into sm64hd.zip and unzips it.
4. Start the patcher: sm64hd\sm64ex-hd.exe
5. Select your own Super Mario 64 (USA) ROM (.z64, 8 MB).
   The patcher builds the game data from your ROM, then starts the game.

Manual way (if you do not want to use rejoin.bat):
  Open Command Prompt in the folder and run:
    copy /b sm64hd.zip.000+sm64hd.zip.001+sm64hd.zip.002 sm64hd.zip
    tar -xf sm64hd.zip

Check the joined file (optional):
  certutil -hashfile sm64hd.zip SHA256
  Must be:
  a7bb7a13d2bca9a2d47356202ca09bac9b445b6e249c0fcb0825fee224ae2f12

Note: This package has no game data and no ROM. You need your own US ROM.
  The US ROM SHA1 is 9bef1128717f958171a4afac3ed78ee2bb4e86ce.
Note: This repository is private. You must be logged in to GitHub to download
the files.
