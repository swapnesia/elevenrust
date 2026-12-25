# Launch an app group on demand

In ElevenRust Start, right-click an app and choose **Add to Start**. Drag one
pinned app onto another to make a group, then click the group to see its
members. Click the group title to rename it; drag more pins into the group to
extend it.

Right-click the group tile and choose **Launch missing apps**. You can also
highlight the tile with the arrow keys and press Shift+F10. Normal clicks still
open the group without launching its members.

Only the first 16 pins are considered. This feature supports local desktop
executables from the installed Start catalog and their argument-free Start
shortcuts. It skips Store apps, command wrappers, script shortcuts and shortcuts
with parameters or a custom working directory. The grouped action does not request elevation. A copy of an
eligible executable already running in the current session is left alone.
Start shows a summary if it skips entries or cannot launch an executable; those
entries can still be opened individually using the normal Start controls.

Nothing new runs in the background and the action never changes Windows
startup. To defer a program until you choose to open a group, first turn off
its own startup option or use Windows **Settings > Apps > Startup** yourself.
Group launch will only reduce sign-in memory for apps that would otherwise
start automatically and that you have not opened yet.
