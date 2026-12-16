// name: Battery guard
// author: WinRust
// description: Shows battery level on the taskbar and warns when battery runs low
// permissions: system

let low = setting("low_percent", 20);

widget "Battery guard" 30.sec {
    let b = battery();
    if b < 0 || b > 100 {
        ""
    } else if b <= low {
        `BAT ${b}% !`
    } else {
        `BAT ${b}%`
    }
}

every 2.min {
    let b = battery();
    if b > 0 && b <= low {
        say(`Battery low: ${b}%`)
    }
}
