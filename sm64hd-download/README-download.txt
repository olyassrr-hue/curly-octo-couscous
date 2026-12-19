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
  3f7340f0df3c702c1e4a923122e80ffc426e51af5ab3a37c63103052910288be

Note: This repository is private. You must be logged in to GitHub to download
the files.
