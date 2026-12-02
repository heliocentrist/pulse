Local Windows-only transparency correction

Preserves the explicit transparent window attribute when a WGL config reports no transparency support. Other platforms retain upstream finalization. Equivalent to the native-window creation correction in https://github.com/emilk/egui/pull/8423 . Original MIT license is retained. Remove this patch when the UI toolkit is upgraded to a release containing that correction.
