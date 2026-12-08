// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
package org.melopresto.conformance.aapmeasure;

import android.app.Activity;
import android.os.Bundle;
import android.view.WindowManager;
import android.widget.TextView;

/**
 * Starts one measurement plan. Start it with
 * {@code am start -n org.melopresto.conformance.aapmeasure/.MeasureActivity --es plan NAME};
 * the plan is the file {@code files/plans/NAME.json} in this app's private
 * storage and the results go to {@code files/out/NAME/}.
 */
public final class MeasureActivity extends Activity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        TextView view = new TextView(this);
        view.setText("AAP measuring host");
        setContentView(view);
        final String plan = getIntent().getStringExtra("plan");
        if (plan == null) {
            view.setText("AAP measuring host: no plan named");
            return;
        }
        Thread worker = new Thread(() -> {
            new PlanRunner(getApplicationContext(), plan).run();
            runOnUiThread(this::finish);
        }, "aap-measure");
        worker.start();
    }
}
