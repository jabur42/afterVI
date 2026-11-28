@echo off
rem afterVI: the settings of test 11 (16.4 fps median on an RTX 2070 8 GB / 24 GB RAM PC).
rem Put this file and victory.exe next to game_scarlett_master.exe in your own dump.
rem First time: afterVI-play.cmd --preload (makes every shader first, a while).
rem --set wins over victory-settings.txt, so the saved F1 settings are not changed.
rem The block cache keeps up to 20 GB of read blocks on C:; change the path for another SSD.
cd /d "%~dp0"
"%~dp0victory.exe" play %* --set VICTORY_DSTORAGE_CACHE=C:\victory-blockcache --set VICTORY_SOFT_VIEWS=copies --set VICTORY_DLSS_PRESET=k --set VICTORY_AMBIENT=0.8 --set VICTORY_AMBIENT_AIR=1.5 --set VICTORY_TEXTURE_NO_WAIT=1 --set VICTORY_TEXTURE_ROOM_PERCENT=94 --set VICTORY_WATER_LIGHT=1 --set VICTORY_SUBMIT_FRAMES=2 --set VICTORY_CARD_STEPS_JOIN=4096 --set VICTORY_DLSS_MODE=balanced
pause
