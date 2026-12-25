# Tugas Reminder

This is a floating Windows widget that shows your college tasks (tugas) and reminds you before they're due. It lives in the system tray, and it can get your deadlines from the LMS for you.

<img src="docs/widget.png" width="360" alt="The widget: four tugas sorted by deadline, each with a colour for how much time is left">

## Run it
1. Download **TugasReminder.exe** from the [latest release](https://github.com/ladishash/tugas-reminder/releases/latest). Put it in its own folder, somewhere you'll keep it, because your tasks are saved next to it.
2. Open it. The first time, it adds itself to the Start menu and to the programs that start when you sign in.

You need Windows 10 or 11. The app isn't code-signed, so Windows may warn you about an unknown publisher.

The widget always starts in the middle of your main monitor. If you close it (Alt+F4, or **Close window** on its taskbar button), it only hides to the tray. To close the app completely, use **Quit** in the tray menu.

It starts when you sign in to Windows, through a Task Scheduler task named "Tugas Reminder". If you don't want that, turn off **Start with Windows** in the tray menu.

If something goes wrong, you'll find the details in `TugasReminder\data\error.log`.

## Use it
- **Drag** the title area ("Tugas" and the line under it) to move the widget.
- **+** (or Ctrl+N) adds a task. Fill in the name, course, deadline and notes. For the deadline you can pick a date on the calendar and set the time, or use the quick buttons.

  <img src="docs/add.png" width="300" alt="Adding a tugas: name, course, deadline with quick buttons, and notes">

- **Click the circle** when a task is done.
- **Double-click** a task to edit it. **Right-click** it to open it in the LMS, edit it, mark it done or delete it.
- **Undo** (or Ctrl+Z) takes back your last tick, deletion or "Clear completed". The button stays for 8 seconds.
- **⌃** collapses the widget to just the header.
- **⋯** opens the settings. This is where you connect and sync the LMS, keep the widget always on top, show completed tugas, change the monitor switching and choose whether it starts with Windows. You can also clear completed tugas or quit the app.
- **—** hides the widget to the tray. Click the tray icon to get it back.

## Build it
You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and the C++ tools from [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/). Then run this in the project folder:

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```

That builds the interface and the app, runs the tests and makes `TugasReminder.exe`. Your tasks are saved in this folder, so move it to where you want to keep it before you start the app.

## Change it yourself
- The app itself is in `src-tauri\src`, written in Rust with [Tauri](https://tauri.app). `main.rs` lists what each file is for.
- The interface is in `ui\src` (`App.tsx` and `components\`). It's React with [shadcn/ui](https://ui.shadcn.com) (Nova style, dark theme), Tailwind CSS and Vite, and Edge WebView2 shows it.
- To rebuild, quit the app from its tray menu and run `build.ps1` again.
- To see the interface in a browser with sample data, run `npm --prefix ui run dev`.
- If you want more shadcn components, run `npx shadcn@latest add <name>` inside `ui`.

## Colours
The colour tells you how much time is left:
- red: overdue
- orange: less than 24 hours
- yellow: less than 3 days
- green: more time than that

## Multi-monitor (default: follow focus)
If you have two monitors, the widget moves to the one you aren't using:

- Use an app on your main monitor, and the widget goes to the top-right of your second monitor.
- Use an app on your second monitor, and the widget hides so it's out of your way. It's still in Alt-Tab and on the taskbar, and it comes back when you use an app on your main monitor.
- Alt-Tab to "Tugas Reminder", or click its taskbar button or tray icon, and it jumps to the center of your main monitor.
- Click the widget while it's on the second monitor, for example to tick off a task, and it stays there.
- Unplug the second monitor, and it comes back to the main one.

Clicking the desktop, taskbar or Start menu doesn't move it. You can drag the widget in this mode, but it only stays there until the next switch.

If you don't like this, choose something else in the tray menu under **Monitor switching**:
- **Follow focus** (the default, what I described above)
- **Move off main when an app is maximized/fullscreen**
- **Only for fullscreen** (games, videos)
- **Never**

## LMS sync (CeLOE / Moodle)
I made this for CeLOE, the LMS of Telkom University, and that's the only one I've tested it with. If you want to use another Moodle site, replace `lms.telkomuniversity.ac.id` in `src-tauri\src`, `ui\src` and `browser-extension`.

The app gets your deadlines through Moodle's private calendar link, so you don't have to enter your password anywhere.

To connect it:
1. In the widget's **⋯** menu (or the tray menu), choose **Connect LMS…**, then click **Open LMS export page**.
2. On the export page, choose **All events** and **Recent and next 60 days**.
3. Click **Get calendar URL** and copy the link.
4. Paste the link into the app and click **Connect & sync**.

After that it syncs every 30 minutes, or whenever you click **Sync LMS now**. New deadlines show up as tugas tagged "LMS", and you get a notification for them. If a lecturer moves a deadline, the tugas moves with it, but anything you've edited yourself is kept. An LMS tugas you delete won't come back.

The calendar link can't tell the app when you've submitted something, so you have to tick it off yourself.

## Browser extension (keeps your list in step with the LMS Timeline)
The `browser-extension` folder has an extension for Chrome, Edge and Brave. It reads your LMS **Timeline** using the login you already have in your browser. When you submit an assignment or quiz, it disappears from the Timeline, and the app then asks if you submitted it.

You only have to install it once:
1. Open `chrome://extensions` (in Edge, `edge://extensions`).
2. Turn on **Developer mode** (top-right).
3. Click **Load unpacked** and choose the `browser-extension` folder. If you only downloaded the app, get `browser-extension.zip` from the [latest release](https://github.com/ladishash/tugas-reminder/releases/latest) and unzip it to a folder you'll keep.
4. Pin the extension: click the puzzle-piece icon, then the pin next to it.

It syncs every 15 minutes, whenever you open an LMS page, and right after you submit something. New Timeline items are added for you, even overdue ones that still accept submissions.

When an item leaves the Timeline before its deadline, you get a notification with **Mark done** and **Open in LMS**. The app doesn't tick it off for you, because items also leave when you only open them, mark them as done or when they're deleted on the LMS. You keep getting reminders until you tick it. If the deadline passes and the item drops off the Timeline, the tugas is marked **Closed on LMS**. If you untick a tugas that was marked closed or submitted, the extension won't touch it again.

The badge on the extension icon shows how many tugas are due within 24 hours. It turns red if one is overdue, and it shows **!** if you need to log in to the LMS again. The widget also tells you when you're logged out, with a **Log in** button.

Click the extension icon to see your list. From there you can tick tugas off, open them in the LMS, click Sync or bring up the widget. In the widget itself, the **↗** on an LMS tugas (or **Open in LMS** in its right-click menu) takes you straight to that assignment.

The extension only talks to the app on your own PC (`127.0.0.1:47321`), and the app refuses requests from websites.

## Reminders
You get a Windows notification 3 days, 1 day, 3 hours and 1 hour before each deadline, and one more when the deadline has passed. When the app starts, you get a single summary.

<img src="docs/reminder.png" width="364" alt="A Windows notification for a quiz due today, with the buttons Mark done, In 1 hour and Open in LMS">

You can click **Mark done**, **Open in LMS**, or **In 1 hour** if you want to be reminded again. When there's less than an hour left, that last one says **In 30 min**. If Windows can't show a reminder, the app keeps trying until it can.

## Files
Your tasks and settings are in `TugasReminder\data\data.json`, and there's a copy in `data.backup.json`. If the file gets damaged, for example in a power cut, the app restores the copy by itself. To get there quickly, use **Open data folder** in the tray menu. Don't share the `data` folder, because your private LMS calendar link is in it too.

If you move the app's folder, run the app once from its new place so the sign-in task and the shortcuts update.
