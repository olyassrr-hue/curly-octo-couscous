SM64 HD - download steps
========================

GitHub blocks single files over 100 MB. So the big sm64hd.zip is split into
3 parts in this folder:

  sm64hd.zip.000  (80 MB)
  sm64hd.zip.001  (80 MB)
  sm64hd.zip.002  (55 MB)

How to get the game on Windows:

1. Download all 3 part files and rejoin.bat.
   Put them in the same folder.
2. Double-click rejoin.bat.
   It joins the parts into sm64hd.zip and unzips it.
3. Start the game: sm64hd\sm64ex-hd.exe

Manual way (if you do not want to use rejoin.bat):
  Open Command Prompt in the folder and run:
    copy /b sm64hd.zip.000+sm64hd.zip.001+sm64hd.zip.002 sm64hd.zip
    tar -xf sm64hd.zip

Check the joined file (optional):
  certutil -hashfile sm64hd.zip SHA256
  Must be:
  cdc3a8509ae585b7a90b32160668b4f15e01e997347d57287442092c1029c77f

Note: This repository is private. You must be logged in to GitHub to download
the files.
