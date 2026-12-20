package dev.rustyhome.feed;

import android.app.Activity;
import android.os.Bundle;
import android.text.InputType;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.Switch;
import android.widget.TextView;

import java.util.List;

/**
 * Companion settings: which sources are on, the subreddit list,
 * Wykop tags, and the refresh interval. Programmatic views, dark
 * theme matching the panel. Saving takes effect on the next panel
 * open / refresh; invalid names are reported, not silently kept.
 */
public final class SettingsActivity extends Activity {

    private Switch redditSwitch;
    private EditText subredditsEdit;
    private Switch wykopSwitch;
    private EditText wykopTagsEdit;
    private Spinner intervalSpinner;
    private TextView messageView;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        FeedSettings settings = FeedSettings.load(this);

        LinearLayout form = new LinearLayout(this);
        form.setOrientation(LinearLayout.VERTICAL);
        form.setBackgroundColor(FeedPanelView.COLOR_BG);
        int pad = dp(20);
        form.setPadding(pad, pad, pad, pad);

        form.addView(heading("rustyhome Feed settings"));

        redditSwitch = toggle("Reddit", settings.redditEnabled);
        form.addView(redditSwitch);
        form.addView(label("Subreddits (comma separated, max "
                + FeedSource.MAX_SUBREDDITS + ")"));
        subredditsEdit = edit(settings.subredditsRaw,
                "android, polska");
        form.addView(subredditsEdit);
        form.addView(note("Fetched as one combined public RSS request "
                + "(reddit.com/r/<sub>/.rss). No login, no API key. "
                + "Reddit rate-limits unauthenticated RSS hard, so "
                + "refreshes are spaced out locally."));

        wykopSwitch = toggle("Wykop", settings.wykopEnabled);
        form.addView(wykopSwitch);
        form.addView(label("Wykop tags (optional, comma separated, max "
                + FeedSource.MAX_TAGS + ")"));
        wykopTagsEdit = edit(settings.wykopTagsRaw, "technologia, polska");
        form.addView(wykopTagsEdit);
        form.addView(note("Main feed: wykop.pl/rss/. Per-tag feeds use "
                + "the historical wykop.pl/tag/<tag>/rss/ form, which "
                + "returned 404 when last checked (2026-12-20); a tag "
                + "that fails shows as a per-source error and the main "
                + "feed keeps working."));

        form.addView(label("Refresh interval (only while the panel "
                + "or app is opened; nothing polls in the background)"));
        intervalSpinner = new Spinner(this);
        String[] labels = new String[FeedSettings.INTERVAL_CHOICES.length];
        int selected = 0;
        for (int i = 0; i < labels.length; i++) {
            int minutes = FeedSettings.INTERVAL_CHOICES[i];
            labels[i] = minutes == 0 ? "Manual only"
                    : minutes < 60 ? minutes + " minutes"
                    : (minutes / 60) + (minutes == 60 ? " hour" : " hours");
            if (minutes == settings.intervalMinutes) selected = i;
        }
        ArrayAdapter<String> adapter = new ArrayAdapter<>(
                this, android.R.layout.simple_spinner_dropdown_item, labels);
        intervalSpinner.setAdapter(adapter);
        intervalSpinner.setSelection(selected);
        form.addView(intervalSpinner);

        messageView = note("");
        messageView.setTextColor(FeedPanelView.COLOR_ERROR);
        form.addView(messageView);

        Button save = new Button(this);
        save.setText("Save");
        save.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                save();
            }
        });
        LinearLayout.LayoutParams saveParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT);
        saveParams.topMargin = dp(16);
        form.addView(save, saveParams);

        form.addView(note("Privacy: this companion is the only rustyhome "
                + "app with the INTERNET permission, and it uses it "
                + "solely to fetch the feeds above. No accounts, no "
                + "tracking, no ads, no third-party code. Items are "
                + "cached on-device for offline reading; tapping an "
                + "item opens it in your browser."));

        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(FeedPanelView.COLOR_BG);
        scroll.addView(form);
        setContentView(scroll);
    }

    private void save() {
        String subsRaw = subredditsEdit.getText().toString();
        String tagsRaw = wykopTagsEdit.getText().toString();
        List<String> badSubs = FeedSource.invalidEntries(subsRaw, true);
        List<String> badTags = FeedSource.invalidEntries(tagsRaw, false);
        if (!badSubs.isEmpty() || !badTags.isEmpty()) {
            StringBuilder msg = new StringBuilder("Invalid names: ");
            for (String bad : badSubs) msg.append(bad).append(' ');
            for (String bad : badTags) msg.append(bad).append(' ');
            msg.append("\nSubreddits: letters, digits, underscore. "
                    + "Tags may also use Polish letters.");
            messageView.setText(msg.toString());
            return;
        }
        FeedSettings settings = FeedSettings.load(this);
        settings.redditEnabled = redditSwitch.isChecked();
        settings.subredditsRaw = subsRaw.trim();
        settings.wykopEnabled = wykopSwitch.isChecked();
        settings.wykopTagsRaw = tagsRaw.trim();
        int index = intervalSpinner.getSelectedItemPosition();
        settings.intervalMinutes = FeedSettings.INTERVAL_CHOICES[index];
        settings.save(this);
        FeedEngine.get(this).refresh(true);
        finish();
    }

    private TextView heading(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextColor(FeedPanelView.COLOR_TEXT);
        view.setTextSize(20);
        view.setPadding(0, 0, 0, dp(16));
        return view;
    }

    private TextView label(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextColor(FeedPanelView.COLOR_TEXT);
        view.setTextSize(14);
        view.setPadding(0, dp(14), 0, dp(4));
        return view;
    }

    private TextView note(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextColor(FeedPanelView.COLOR_MUTED);
        view.setTextSize(12);
        view.setPadding(0, dp(6), 0, dp(6));
        return view;
    }

    private Switch toggle(String text, boolean checked) {
        Switch view = new Switch(this);
        view.setText(text);
        view.setTextColor(FeedPanelView.COLOR_TEXT);
        view.setTextSize(16);
        view.setChecked(checked);
        view.setPadding(0, dp(12), 0, 0);
        return view;
    }

    private EditText edit(String value, String hint) {
        EditText view = new EditText(this);
        view.setText(value);
        view.setHint(hint);
        view.setTextColor(FeedPanelView.COLOR_TEXT);
        view.setHintTextColor(FeedPanelView.COLOR_MUTED);
        view.setInputType(InputType.TYPE_CLASS_TEXT
                | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        view.setSingleLine(false);
        return view;
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
